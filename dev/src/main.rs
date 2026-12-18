// リリース版は、黒いコンソールの窓を出さない (デバッグ版は、出力を見られるように、そのまま)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod data;
mod discord;
mod chat;
mod display;
mod editor;
mod gfx;
mod hitsound;
mod osz;
mod library;
mod media;
mod miniplayer;
mod mfmedia;
mod music;
mod newsong;
mod play;
mod result;
mod select;
mod spectrum;
mod settings;
mod settings_screen;
mod social;
mod sfx;
mod title;
mod transport;

use gfx::damp;
use macroquad::prelude::*;

pub enum Go {
    Title,
    Select(usize),
    /// プレイを途中で抜けた: 曲選択へ戻り、その位置から曲の続きを流す
    SelectResume(usize, f32),
    Play(usize, usize),
    /// 設定 (戻り先: Some(曲) なら曲選択、None ならタイトル)
    Settings(Option<usize>),
    Edit(usize, usize),
    /// 新しく作った曲をエディタで開く
    EditNew(std::path::PathBuf),
    /// 譜面作成の曲選択 (編集する曲を選ぶ)
    SelectEdit(usize),
    /// 保存した譜面を読み直して、譜面作成の曲選択へ
    ReloadEdit(usize),
    /// 保存した譜面を読み直して曲選択へ
    Reload(usize),
    /// 取り込んだ譜面を読み直して、その曲を選んだ曲選択へ (true なら譜面作成の曲選択)
    ReloadTo(std::path::PathBuf, bool),
    /// 曲が終わった: リザルト画面へ
    Result(result::ResultData),
    Quit,
}

enum Scene {
    Title(title::Title),
    Select(select::Select),
    Play(play::Play),
    Editor(Box<editor::Editor>),
    Result(Box<result::ResultScreen>),
}

/// ウィンドウ (タスクバー・タイトルバー) のアイコン: assets/icon_256.png を縮めて作る
fn window_icon() -> Option<macroquad::miniquad::conf::Icon> {
    let img = image::load_from_memory(include_bytes!("../assets/icon_256.png")).ok()?.to_rgba8();
    let px = |s: u32| image::imageops::resize(&img, s, s, image::imageops::FilterType::Lanczos3).into_raw();
    let (s, m, b) = (px(16), px(32), px(64));
    Some(macroquad::miniquad::conf::Icon { small: s.try_into().ok()?, medium: m.try_into().ok()?, big: b.try_into().ok()? })
}

fn conf() -> Conf {
    Conf {
        icon: window_icon(),
        window_title: "KAWAII//CYBER".to_owned(),
        window_width: 1280,
        window_height: 720,
        high_dpi: true,
        sample_count: [1, 2, 4][settings::get().msaa.min(2) as usize],
        ..Default::default()
    }
}

fn env_usize(k: &str) -> usize {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(0)
}

#[macroquad::main(conf)]
async fn main() {
    // 起動直後に、真っ黒ではなくうめ色の画面を 1 フレーム出す (フォントなどを読み込む間)
    clear_background(gfx::hex(0x150b20, 1.0));
    next_frame().await;
    settings::load();
    gfx::init_assets();
    if std::env::var("KC_LIB_TEST").is_ok() {
        library::selftest();
        return;
    }
    if std::env::var("KC_SOCIAL_TEST").is_ok() {
        social::selftest();
        return;
    }
    if std::env::var("KC_SFXTEST").is_ok() {
        sfx::selftest();
        hitsound::selftest();
        return;
    }
    // 曲の一覧 (カバー画像のデコードなど) を読む前に、ローディング画面を 1 フレーム見せる
    gfx::draw_loading("起動しています", 1.0, 1.0);
    next_frame().await;
    if settings::get().display != 0 {
        display::apply(settings::get().display);
    }
    if std::env::var("KC_DISPLAY_TEST").is_ok() {
        // 表示方式の切り替えテスト: 各モードで画面サイズを出力
        for (name, m) in [("window", 0u8), ("borderless", 1), ("fullscreen", 2), ("window", 0)] {
            display::apply(m);
            for fr in 0..60 {
                display::tick();
                if fr % 30 == 29 {
                    println!("   frame {} {}x{}", fr, screen_width() as i32, screen_height() as i32);
                }
                clear_background(BLACK);
                next_frame().await;
            }
            println!("{:<10} {}x{}", name, screen_width() as i32, screen_height() as i32);
        }
        return;
    }
    // .kawaiicy を開いて (ダブルクリック・ドロップ・コマンドラインで) 起動したときは、取り込んでからその曲を選ぶ
    let args_files: Vec<std::path::PathBuf> = std::env::args().skip(1).map(std::path::PathBuf::from).filter(|p| p.extension().and_then(|e| e.to_str()).map(|e| ["kawaiicy", "osz", "zip"].iter().any(|x| e.eq_ignore_ascii_case(x))).unwrap_or(false)).collect();
    // 開発用 (KC_ASYNC_IMPORT=1): 起動時の取り込みも、ドロップのときと同じ裏の取り込みで行う
    let async_test = std::env::var("KC_ASYNC_IMPORT").is_ok() && !args_files.is_empty();
    if async_test {
        library::start_import(args_files.clone(), false);
    }
    let args_files: Vec<std::path::PathBuf> = if async_test { Vec::new() } else { args_files };
    let startup_import = if args_files.is_empty() { None } else { library::import_many(&args_files).map(|(_, p)| p) };
    let mut songs = data::songs();
    if std::env::var("KC_RELOAD_TEST").is_ok() {
        // 開発用: 変わっていない曲を使い回すので、2 回目以降の再読み込みは速いはず
        for _ in 0..2 {
            songs = data::songs_reload(std::mem::take(&mut songs));
        }
    }
    data::load_bests(&mut songs);
    // 開発用: KC_LONG_TITLE=1 で全曲のタイトル・アーティストを長くして、短縮表示を確かめる
    if std::env::var("KC_LONG_TITLE").is_ok() {
        for s in songs.iter_mut() {
            s.title = format!("{} とても長いタイトルの曲 The Quick Brown Fox Jumps Over The Lazy Dog", s.title);
            s.artist = format!("{} feat. たくさんのアーティスト Artist A, Artist B, Artist C", s.artist);
        }
    }
    let mut open_settings = std::env::var("KC_SETTINGS").is_ok();
    if std::env::var("KC_COVER_TEST").is_ok() {
        // ユーザーの譜面は触らず、コピーで試す
        let Some(s) = songs.iter().find(|s| s.bundle.is_some()) else { return };
        let dir = std::env::temp_dir().join("kc_cover_test");
        let _ = std::fs::create_dir_all(&dir);
        let copy = dir.join("t.kawaiicy");
        std::fs::copy(s.bundle.as_ref().unwrap(), &copy).unwrap();
        let png = dir.join("c.png");
        image::RgbaImage::from_pixel(400, 400, image::Rgba([255, 120, 180, 255])).save(&png).unwrap();
        let small = dir.join("s.png");
        image::RgbaImage::from_pixel(100, 100, image::Rgba([0, 0, 0, 255])).save(&small).unwrap();
        println!("small: {:?}", data::set_cover(&copy, &small));
        println!("set: {:?}", data::set_cover(&copy, &png));
        println!("set again: {:?}", data::set_cover(&copy, &png));
        match data::load_kawaiicy(&copy) {
            Some(r) => println!("reload: cover {} notes {:?} (orig {:?}) audio {} video {}", r.cover.is_some(), r.charts.iter().map(|c| c.len()).collect::<Vec<_>>(), s.charts.iter().map(|c| c.len()).collect::<Vec<_>>(), r.has_audio(), r.has_video()),
            None => println!("reload FAILED"),
        }
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let mut scene = match std::env::var("KC_SCENE").as_deref() {
        Ok("selectedit") => {
            let mut s = select::Select::new_edit(env_usize("KC_SONG"), songs.len());
            s.dev_confirm();
            Scene::Select(s)
        }
        Ok("select") => Scene::Select(select::Select::new(env_usize("KC_SONG"), songs.len())),
        Ok("play") => Scene::Play(play::Play::new(env_usize("KC_SONG"), 0, &songs)),
        Ok("result") => Scene::Result(Box::new(result::ResultScreen::new(
            result::ResultData { song: env_usize("KC_SONG"), diff: 0, score: 962_345, acc: 98.43, max_combo: 301, perfect: 280, great: 38, good: 6, miss: 2 },
            950_120,
            true,
        ))),
        Ok("settings") => {
            open_settings = true;
            Scene::Title(title::Title::new())
        }
        Ok("newsongtest") => {
            for l in editor::newsong_selftest(&std::env::var("KC_MEDIA").unwrap_or_default()) {
                println!("{}", l);
            }
            return;
        }
        Ok("holdtest") => {
            for l in play::Play::hold_selftest(&songs) {
                println!("{}", l);
            }
            return;
        }
        Ok("edit") => match editor::Editor::new(env_usize("KC_SONG"), 0, &songs) {
            Some(mut e) if std::env::var("KC_META_TEST").is_ok() => {
                for l in e.meta_selftest(&songs) {
                    println!("{}", l);
                }
                return;
            }
            Some(mut e) if std::env::var("KC_DIFF_TEST").is_ok() => {
                for l in e.diff_selftest(&songs) {
                    println!("{}", l);
                }
                return;
            }
            Some(mut e) if std::env::var("KC_TAP_TEST").is_ok() => {
                for l in e.tap_selftest() {
                    println!("{}", l);
                }
                return;
            }
            Some(mut e) if std::env::var("KC_EDIT_TEST").is_ok() => {
                for l in e.selftest(&songs) {
                    println!("{}", l);
                }
                return;
            }
            Some(e) => Scene::Editor(Box::new(e)),
            None => Scene::Title(title::Title::new()),
        },
        _ => Scene::Title(title::Title::new()),
    };
    // .kawaiicy を開いて起動したときは、その曲を選んだ曲選択から始める
    if let Some(p) = &startup_import {
        if let Some(i) = songs.iter().position(|s| s.bundle.as_ref() == Some(p)) {
            scene = Scene::Select(select::Select::new(i, songs.len()));
        }
    }
    let mut fade = 1.0f32;
    let mut music = music::Music::new();
    music.ui_open = std::env::var("KC_PANEL").is_ok();
    // 起動したときにロビーで流れる曲は、毎回ランダム
    if settings::get().display == 0 {
        display::apply_resolution(settings::get().resolution);
    }
    let first = if settings::get().random_start { music::random_audio_song(&songs) } else { (0..songs.len()).find(|i| songs[*i].has_audio()) };
    if let Some(i) = first {
        music.play(&songs, i);
    }
    let mut pending: Option<Go> = None;
    // 設定画面では曲を止める (メトロノームを聞き取れるように)。出るときに再開する
    let mut paused_for_settings = false;
    // 設定サイドバー (ロビー・ホームの上に重ねて開く)
    let mut overlay: Option<settings_screen::SettingsScreen> = if open_settings { Some(settings_screen::SettingsScreen::new(None)) } else { None };
    // 重い切り替えの前に、ローディング画面を最低 1 フレームは画面に出してから処理を始める
    let mut covered_once = false;
    let mut loading_msg: &str = "読み込み中";

    let mut frame_t0 = std::time::Instant::now();
    let mut pres_key = String::new();
    let mut last_drop: Vec<std::path::PathBuf> = Vec::new();
    let mut chat: Option<chat::Chat> = if std::env::var("KC_CHAT").is_ok() { Some(chat::Chat::new(true)) } else if std::env::var("APPDATA").map(|a| std::path::Path::new(&a).join("kawaiicyber").join("discord_token.txt").exists()).unwrap_or(false) { Some(chat::Chat::new(false)) } else { None };
    let mut pres_start = discord::unix_now();
    let (mut prof_n, mut prof_sum, mut prof_max, mut prof_wmax) = (0u32, 0.0f32, 0.0f32, 0.0f32);
    loop {
        let dt = get_frame_time().min(0.05);
        let t = get_time();

        display::tick();
        display::install_ime_hook();
        music.update(&songs);
        // ドラッグ&ドロップで .kawaiicy を取り込む (ホームと曲選択のとき)
        {
            let n = macroquad::miniquad::window::dropped_file_count();
            if n > 0 {
                let paths: Vec<std::path::PathBuf> = (0..n).filter_map(macroquad::miniquad::window::dropped_file_path).collect();
                if paths != last_drop {
                    last_drop = paths.clone();
                    let edit = matches!(&scene, Scene::Select(s) if s.is_edit());
                    if matches!(scene, Scene::Title(_) | Scene::Select(_)) && pending.is_none() {
                        library::start_import(paths, edit);
                    }
                }
            }
        }
        // 裏で進めていた取り込みが終わったら、読み直してその曲を選ぶ
        if pending.is_none() {
            if let Some((edit, res)) = library::poll_import() {
                if let Some((_, p)) = res {
                    pending = Some(Go::ReloadTo(p, edit));
                }
            }
        }
        miniplayer::update_block(&music);
        music.loop_one = matches!(scene, Scene::Select(_));
        let chat_on = chat.as_ref().map(|c| c.open).unwrap_or(false);
        gfx::set_key_block(overlay.is_some() || chat_on);
        if overlay.is_some() || chat_on {
            gfx::set_mouse_block(true);
            music.ui_open = false;
        }
        let req = match &mut scene {
            Scene::Title(s) => s.frame(dt, t, &songs, &mut music),
            Scene::Select(s) => s.frame(dt, t, &songs, &mut music),
            Scene::Play(s) => s.frame(dt, t, &songs),
            Scene::Editor(s) => s.frame(dt, t, &songs),
            Scene::Result(s) => s.frame(dt, t, &songs),
        };
        if library::importing() {
            let (w, h) = (screen_width(), screen_height());
            let u = h / 720.0;
            draw_rectangle(w * 0.5 - 130.0 * u, 58.0 * u, 260.0 * u, 36.0 * u, gfx::hex(0x120a1c, 0.92));
            draw_rectangle(w * 0.5 - 130.0 * u, 58.0 * u, 3.0 * u, 36.0 * u, gfx::hex(gfx::NPINK, 1.0));
            gfx::text_c("取り込んでいます…", w * 0.5, 82.0 * u, 14.0 * u, WHITE);
        }
        // 設定は画面を切り替えず、サイドバーを重ねて開く (ロビー・ホームだけ)
        let in_lobby = matches!(scene, Scene::Title(_) | Scene::Select(_));
        let tb = gfx::TB_REQ.swap(0, std::sync::atomic::Ordering::Relaxed);
        let mut req = req;
        if matches!(req, Some(Go::Settings(_))) {
            req = None;
            if overlay.is_none() {
                crate::sfx::play("menu-options-click");
            }
            if overlay.is_none() {
                overlay = Some(settings_screen::SettingsScreen::new(None));
            }
        }
        if tb == 1 && in_lobby {
            crate::sfx::play(if overlay.is_some() { "click-close" } else { "menu-options-click" });
            overlay = if overlay.is_some() { None } else { Some(settings_screen::SettingsScreen::new(None)) };
        } else if tb == 2 && !matches!(scene, Scene::Title(_)) && !matches!(scene, Scene::Play(_) | Scene::Editor(_)) {
            overlay = None;
            if req.is_none() {
                req = Some(Go::Title);
            }
        }
        if !in_lobby {
            overlay = None;
        }
        if pending.is_none() {
            pending = req;
        }
        if let Some(o) = &mut overlay {
            if o.frame(dt, t).is_some() {
                crate::sfx::play("click-close");
                overlay = None;
            }
        }
        // チャット (F9 かツールバーの吹き出しで開閉。ホームと曲選択で使える)
        if (tb == 3 || is_key_pressed(KeyCode::F9)) && in_lobby {
            overlay = None;
            match &mut chat {
                Some(c) => c.toggle(),
                None => chat = Some(chat::Chat::new(true)),
            }
            crate::sfx::play("menu-options-click");
        }
        if let Some(c) = &mut chat {
            if tb == 1 && c.open {
                c.toggle();
            }
            if c.open && (!in_lobby || overlay.is_some() || is_key_pressed(KeyCode::Escape)) {
                c.open = false;
            }
            if std::env::var("KC_CHAT_LOGIN").is_ok() {
                c.dev_login();
            }
            c.frame(dt, t);
            gfx::CHAT_UNREAD.store(c.unread() as u32, std::sync::atomic::Ordering::Relaxed);
            c.vc_sfx();
            let (ic, mu, de) = c.vc_state();
            gfx::VC_STATE.store(ic as u8 | (mu as u8) << 1 | (de as u8) << 2, std::sync::atomic::Ordering::Relaxed);
            let rq = gfx::VC_REQ.swap(0, std::sync::atomic::Ordering::Relaxed);
            if rq != 0 {
                c.vc_request(rq);
            }
            gfx::CHAT_OPEN.store(c.open, std::sync::atomic::Ordering::Relaxed);
        }
        let chat_open = chat.as_ref().map(|c| c.open).unwrap_or(false);
        gfx::OVERLAY_OPEN.store(overlay.is_some() || chat_open, std::sync::atomic::Ordering::Relaxed);
        // 音補正のメトロノームが見えている間は、曲を止める (聞き取れるように)
        let want_pause = overlay.as_ref().map(|o| o.metronome_active()).unwrap_or(false);
        if want_pause && music.is_playing() {
            music.pause();
            paused_for_settings = true;
        } else if !want_pause && paused_for_settings {
            music.resume();
            paused_for_settings = false;
        }
        if settings::get().show_fps {
            let u = screen_height() / 720.0;
            gfx::text_l(&format!("{} FPS", get_fps()), 12.0 * u, screen_height() - 66.0 * u, 12.0 * u, gfx::hex(0xffffff, 0.7));
        }

        // Discord のアクティビティ (いまの画面・遊んでいる曲)
        {
            let (key, details, state) = match &scene {
                Scene::Title(_) => ("title".to_string(), "ホームにいる".to_string(), "KAWAII//CYBER".to_string()),
                Scene::Select(s) => {
                    if s.is_edit() {
                        ("selectedit".to_string(), "譜面作成の曲を選んでいる".to_string(), format!("{} 曲", songs.len()))
                    } else {
                        ("select".to_string(), "曲を選んでいる".to_string(), format!("{} 曲から", songs.len()))
                    }
                }
                Scene::Play(p) => {
                    let (si, di) = p.info();
                    match songs.get(si) {
                        Some(s) => {
                            let d = s.diffs.get(di);
                            (format!("play{}-{}", si, di), format!("♪ {}", discord::clip(&s.title)), format!("{} / {}", discord::clip(&s.artist), d.map(|d| format!("{} Lv.{}", d.name, d.level)).unwrap_or_default()))
                        }
                        None => ("play".to_string(), "プレイ中".to_string(), String::new()),
                    }
                }
                Scene::Editor(e) => {
                    let t = songs.get(e.song_index()).map(|s| discord::clip(&s.title)).unwrap_or_default();
                    ("edit".to_string(), "譜面を作っている".to_string(), t)
                }
                Scene::Result(r) => {
                    let (si, score) = r.info();
                    let t = songs.get(si).map(|s| discord::clip(&s.title)).unwrap_or_default();
                    ("result".to_string(), "リザルトを見ている".to_string(), format!("{} / {:07}", t, score))
                }
            };
            if !settings::get().discord_presence {
                discord::set(None);
            } else {
                if key != pres_key {
                    pres_key = key;
                    pres_start = discord::unix_now();
                }
                discord::set(Some(discord::Info { details, state, start: Some(pres_start), small: None }));
            }
        }

        // 画面遷移フェード
        if pending.is_some() {
            fade = damp(fade, 1.0, 14.0, dt);
            loading_msg = match pending.as_ref() {
                Some(Go::Play(..)) => "曲を読み込んでいます",
                Some(Go::Edit(..)) | Some(Go::EditNew(_)) => "エディタを開いています",
                Some(Go::Reload(_)) | Some(Go::ReloadEdit(_)) => "譜面を読み込んでいます",
                Some(Go::Result(_)) => "結果を集計しています",
                _ => "読み込み中",
            };
            if fade > 0.97 && !covered_once {
                covered_once = true; // この 1 フレームでローディング画面を表示する (処理は次のフレーム)
            } else if fade > 0.97 {
                covered_once = false;
                let go = pending.take().unwrap();
                match go {
                    Go::Title => scene = Scene::Title(title::Title::new()),
                    Go::Select(i) => scene = Scene::Select(select::Select::new(i, songs.len())),
                    Go::SelectEdit(i) => scene = Scene::Select(select::Select::new_edit(i, songs.len())),
                    Go::EditNew(path) => {
                        music.stop();
                        songs = data::songs();
                        data::load_bests(&mut songs);
                        let idx = songs.iter().position(|s| s.bundle.as_ref() == Some(&path)).unwrap_or(0);
                        scene = match editor::Editor::new(idx, 0, &songs) {
                            Some(e) => Scene::Editor(Box::new(e)),
                            None => Scene::Select(select::Select::new_edit(idx, songs.len())),
                        };
                    }
                    Go::ReloadEdit(i) => {
                        songs = data::songs();
                        data::load_bests(&mut songs);
                        scene = Scene::Select(select::Select::new_edit(i.min(songs.len().saturating_sub(1)), songs.len()));
                    }
                    Go::SelectResume(i, pos) => {
                        music.play_from(&songs, i, pos);
                        scene = Scene::Select(select::Select::new(i, songs.len()));
                    }
                    Go::Play(i, d) => {
                        music.stop();
                        scene = Scene::Play(play::Play::new(i, d, &songs));
                    }
                    Go::Settings(_) => {}
                    Go::Edit(i, d) => {
                        music.stop();
                        scene = match editor::Editor::new(i, d, &songs) {
                            Some(e) => Scene::Editor(Box::new(e)),
                            None => Scene::Select(select::Select::new_edit(i, songs.len())),
                        };
                    }
                    Go::ReloadTo(p, edit) => {
                        songs = data::songs_reload(std::mem::take(&mut songs));
                        data::load_bests(&mut songs);
                        let idx = songs.iter().position(|s| s.bundle.as_ref() == Some(&p)).unwrap_or(0);
                        scene = Scene::Select(if edit { select::Select::new_edit(idx, songs.len()) } else { select::Select::new(idx, songs.len()) });
                    }
                    Go::Reload(i) => {
                        songs = data::songs_reload(std::mem::take(&mut songs));
                        data::load_bests(&mut songs);
                        scene = Scene::Select(select::Select::new(i.min(songs.len().saturating_sub(1)), songs.len()));
                    }
                    Go::Result(d) => {
                        // ベストスコアを記録して、画面の表示にも反映する
                        let (new_best, before) = data::record_best(&songs[d.song], d.diff, d.score);
                        if new_best {
                            if let Some(df) = songs[d.song].diffs.get_mut(d.diff) {
                                df.best = d.score;
                            }
                        }
                        scene = Scene::Result(Box::new(result::ResultScreen::new(d, before, new_best)));
                    }
                    Go::Quit => return,
                }
            }
        } else {
            fade = damp(fade, 0.0, 10.0, dt);
        }
        if std::env::var("KC_LOADING").is_ok() {
            fade = 1.0; // 開発用: ローディング画面の見た目を確かめる
        }
        if fade > 0.003 {
            gfx::draw_loading(loading_msg, fade.min(1.0), gfx::smooth((fade - 0.55) / 0.45));
        }

        display::draw_ime_overlay();
        // 開発用: KC_SHOT=<path> KC_SHOT_AT=<sec> で自分の描画を書き出して終了 (他ウィンドウを写さない)
        if let Ok(p) = std::env::var("KC_SHOT") {
            let at: f64 = std::env::var("KC_SHOT_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(5.0);
            if t > at {
                let mut img = get_screen_data();
                for px in img.bytes.chunks_mut(4) {
                    px[3] = 255;
                }
                img.export_png(&p);
                return;
            }
        }
        // カクつきの記録: 1 フレームが 60ms を超えたら、%APPDATA%kawaiicyberspikes.log に、時刻・画面・長さを足す (原因を探すための記録)
        if get_frame_time() > 0.06 && std::env::var("KC_SHOT").is_err() {
            if let Ok(a) = std::env::var("APPDATA") {
                use std::io::Write;
                let name = match &scene { Scene::Title(_) => "title", Scene::Select(_) => "select", Scene::Play(_) => "play", Scene::Editor(_) => "editor", Scene::Result(_) => "result" };
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(&a).join("kawaiicyber").join("spikes.log")) {
                    let _ = writeln!(f, "{:.1}s {} {:.0} ms", t, name, get_frame_time() * 1000.0);
                }
            }
        }
        // 計測 (KC_PROF=1): 1 フレームの CPU 時間 (描画の命令を作る時間。垂直同期の待ちは含まない) の平均を 2 秒ごとに出す
        if std::env::var("KC_PROF").is_ok() {
            prof_n += 1;
            prof_sum += frame_t0.elapsed().as_secs_f32();
            prof_max = prof_max.max(frame_t0.elapsed().as_secs_f32());
            prof_wmax = prof_wmax.max(get_frame_time());
            if prof_n >= 120 {
                eprintln!("[prof] cpu avg {:.2} max {:.2} ms / wall max {:.2} ms (frames {})", prof_sum / prof_n as f32 * 1000.0, prof_max * 1000.0, prof_wmax * 1000.0, prof_n);
                prof_n = 0;
                prof_sum = 0.0;
                prof_max = 0.0;
                prof_wmax = 0.0;
            }
        }
        // FPS の上限 (設定): 余った時間は眠って待つ。ほかのウィンドウを触っている間は、30 FPS に落として CPU・GPU を休ませる
        let unfocused = std::env::var("KC_SHOT").is_err() && !display::is_focused();
        if let Some(&cap0) = display::FPS_CAPS.get(settings::get().fps_cap as usize) {
            let cap = if unfocused { if cap0 == 0 { 30 } else { cap0.min(30) } } else { cap0 };
            if cap > 0 {
                let target = std::time::Duration::from_secs_f64(1.0 / cap as f64);
                let e = frame_t0.elapsed();
                if e < target {
                    std::thread::sleep(target - e);
                }
            }
        }
        next_frame().await;
        frame_t0 = std::time::Instant::now();
    }
}
