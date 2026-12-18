use crate::data::*;
use crate::gfx::*;
use crate::Go;
use macroquad::prelude::*;

// レーン: 0=S(左サイド) 1..4=D F J K  5=L(右サイド)
fn keys() -> [KeyCode; 6] {
    crate::settings::get().keys
}

// macroquad の 3D は右手系で +x が画面の左に出るため、S(lane 0) を +x に置く
const LANE_X: [f32; 6] = [2.625, 1.5, 0.5, -0.5, -1.5, -2.625];
const LANE_HW: [f32; 6] = [0.44, 0.47, 0.47, 0.47, 0.47, 0.44];
const LANE_COL: [u32; 6] = [NVIOLET, CYAN, NPINK, NPINK, CYAN, NVIOLET];

// ノーツの流れる速さは設定 (settings::note_speed) から。self.speed を使う
const FAR: f32 = 46.0;
// SPACE ノーツ・衝撃波の色 (緑)
const SPACE_GREEN: u32 = 0x3ee88a;
const WIN_MISS: f32 = 0.14;
// コンボ数字をレーンの床に貼る位置 (手前の端 z と、奥行き)
const COMBO_Z0: f32 = 2.6;
const COMBO_DEPTH: f32 = 5.4;

/// lane 0..=5 = S D F J K L、6 = SPACE。dur > 0 はロングノーツ
struct Note {
    t: f32,
    dur: f32,
    lane: usize,
    /// 判定が終わった (叩いた / 見逃した / ロングを最後まで押した・途中で離した)
    done: bool,
    /// ロングノーツの頭を叩いて押している最中
    holding: bool,
    /// ロングノーツ: ここまでに押せていた秒数 (離しても消えず、終わった時点の割合で判定する)
    got: f32,
}

/// 再生中の音声。Player は paused で用意しておき、カウントイン後に play する
struct Audio {
    _sink: rodio::stream::MixerDeviceSink,
    player: rodio::Player,
}

impl Audio {
    fn open(bytes: std::sync::Arc<[u8]>) -> Option<Audio> {
        let sink = rodio::DeviceSinkBuilder::open_default_sink().ok()?;
        let player = rodio::Player::connect_new(sink.mixer());
        player.pause();
        player.set_volume(crate::settings::volume());
        let dec = rodio::Decoder::new(std::io::Cursor::new(bytes)).ok()?;
        player.append(dec);
        Some(Audio { _sink: sink, player })
    }

    /// 動画などから Media Foundation でデコードした PCM
    fn from_pcm(pcm: &crate::mfmedia::Pcm) -> Option<Audio> {
        let sink = rodio::DeviceSinkBuilder::open_default_sink().ok()?;
        let player = rodio::Player::connect_new(sink.mixer());
        player.pause();
        player.set_volume(crate::settings::volume());
        player.append(crate::media::pcm_source(pcm, 0.0, None)?);
        Some(Audio { _sink: sink, player })
    }
}

/// 背景動画。別スレッドでデコードして、再生時刻に合う最新フレームをテクスチャに載せる
struct Video {
    rx: std::sync::mpsc::Receiver<crate::mfmedia::VideoFrame>,
    pending: Option<crate::mfmedia::VideoFrame>,
    tex: Option<Texture2D>,
}

impl Video {
    fn open(song: &Song) -> Option<Video> {
        song.video_entry.as_ref()?;
        let bundle = song.bundle.clone()?;
        let entry = song.video_entry.clone()?;
        let (tx, rx) = std::sync::mpsc::sync_channel(6);
        std::thread::spawn(move || {
            if let Some(p) = crate::media::extract(&bundle, &entry) {
                crate::mfmedia::stream_video(&p.to_string_lossy(), tx, [640u32, 960, 1280][crate::settings::get().quality as usize]);
            }
        });
        Some(Video { rx, pending: None, tex: None })
    }

    /// clock までのフレームを取り込む
    fn update(&mut self, clock: f32) {
        loop {
            let f = match self.pending.take() {
                Some(f) => f,
                None => match self.rx.try_recv() {
                    Ok(f) => f,
                    Err(_) => break,
                },
            };
            if f.pts <= clock + 0.005 {
                match &self.tex {
                    Some(t) if t.width() as u32 == f.w && t.height() as u32 == f.h => {
                        t.update(&Image { bytes: f.rgba, width: f.w as u16, height: f.h as u16 });
                    }
                    _ => {
                        let t = Texture2D::from_rgba8(f.w as u16, f.h as u16, &f.rgba);
                        t.set_filter(FilterMode::Linear);
                        self.tex = Some(t);
                    }
                }
            } else {
                self.pending = Some(f);
                break;
            }
        }
    }
}

struct Ring {
    lane: usize,
    age: f32,
}

pub struct Play {
    audio: Option<Audio>,
    started: Option<std::time::Instant>,
    /// Media Foundation の音声デコード待ち
    audio_wait: bool,
    /// 判定の総数 (ロングは頭と尻で 2)
    units: f32,
    video: Option<Video>,
    song: usize,
    diff: usize,
    notes: Vec<Note>,
    clock: f32,
    end: f32,
    score: f32,
    score_i: f32,
    combo: u32,
    max_combo: u32,
    combo_pop: f32,
    hp: f32,
    hp_show: f32,
    judged: u32,
    acc_sum: f32,
    judge: (&'static str, u32),
    judge_t: f32,
    flash: [f32; 6],
    held: [bool; 6],
    roll: f32,
    roll_vel: f32,
    space_fx: f32,
    rumble: f32,
    rings: Vec<Ring>,
    intro: f32,
    shake: f32,
    /// エディタ用: 拍の分割数 (1 なら拍線のみ)
    grid_div: u32,
    /// 判定の内訳 (リザルト用)
    n_perfect: u32,
    n_great: u32,
    n_good: u32,
    n_miss: u32,
    /// コンボ数字を描いたテクスチャ (レーンの床に貼る)
    combo_rt: Option<RenderTarget>,
    combo_drawn: u32,
    /// ノーツの流れる速さ
    speed: f32,
    /// エディタ: 編集中の拍位置 (曲データの拍より優先)
    beats_override: Option<Vec<f32>>,
    /// ノーツを叩いたときの音
    hits: crate::hitsound::HitSounds,
    /// 一時停止
    paused: bool,
    pause_sel: usize,
    /// カウントインで最後に鳴らした数字
    cnt_n: i32,
    pause_at: Option<std::time::Instant>,
    /// 再開前のカウントダウン (秒)
    resume_cd: f32,
    /// 一時停止中に開いたゲームオプション
    opts: Option<crate::settings_screen::SettingsScreen>,
}

impl Play {
    /// Discord のアクティビティ用: (曲, 難易度)
    pub fn info(&self) -> (usize, usize) {
        (self.song, self.diff)
    }

    pub fn new(song: usize, diff: usize, songs: &[Song]) -> Self {
        Self::build(song, diff, songs, false)
    }

    /// エディタ用: 音声・動画なし。ノーツは set_view で毎フレーム渡す
    pub fn for_editor(song: usize, diff: usize, songs: &[Song]) -> Self {
        Self::build(song, diff, songs, true)
    }

    fn build(song: usize, diff: usize, songs: &[Song], editor: bool) -> Self {
        let prof_t0 = std::time::Instant::now();
        let s = &songs[song];
        let mut notes = Vec::new();
        if let Some(chart) = s.charts.get(diff).or(s.charts.last()) {
            // 実譜面 (.kawaiicy)
            for n in chart {
                notes.push(Note { t: n.t, dur: n.dur, lane: n.lane as usize, done: false, holding: false, got: 0.0 });
            }
        } else {
            // デモ曲: 自動生成
            let beat = 60.0 / s.bpm as f32;
            let steps = ((s.len_s as f32).min(70.0) / (beat * 0.5)) as u32;
            let mut side = 0usize;
            for k in 0..steps {
                let r = hash(k.wrapping_mul(7) + song as u32 * 131);
                let density = [0.35, 0.55, 0.7][diff.min(2)];
                if r > density {
                    continue;
                }
                let t = 3.0 + k as f32 * beat * 0.5;
                let lane = if k % 32 == 16 {
                    6
                } else if k % 11 == 5 {
                    side ^= 1;
                    if side == 0 { 0 } else { 5 }
                } else {
                    1 + (hash(k + 5000) * 4.0) as usize % 4
                };
                // 動作確認用に、ときどきロングノーツにする
                let dur = if lane != 6 && k % 13 == 3 { beat * 2.0 } else { 0.0 };
                notes.push(Note { t, dur, lane, done: false, holding: false, got: 0.0 });
            }
        }
        if editor {
            notes.clear();
        }
        let units: f32 = notes.iter().map(|n| if n.dur > 0.0 { 2.0 } else { 1.0 }).sum();
        // 終わり: ノーツが尽きても止めず、曲 (音声・動画) が終わるまで流す。
        // エンドマーカーがあれば、そこで終える (余韻が長い曲用。ただし最後のノーツより前にはしない)。音声のないデモ曲だけ、ラストノーツの少し後
        let note_end = notes.last().map(|n| n.t + n.dur).unwrap_or(10.0);
        let end = match (s.has_audio(), s.end) {
            (true, Some(e)) => (e + 0.5).max(note_end + 0.5),
            (true, None) => (note_end + 2.5).max(s.len_s as f32 + 0.5),
            (false, _) => note_end + 2.5,
        };
        // 音声の準備。KC_MUTE=1 で無効化 (開発用)
        let mut audio = None;
        let mut audio_wait = false;
        if std::env::var("KC_MUTE").is_err() && !editor {
            if let Some(bytes) = s.audio_bytes() {
                let at = std::time::Instant::now();
                audio = Audio::open(bytes);
                if std::env::var("KC_PROF").is_ok() {
                    eprintln!("[prof] Audio::open {:.0} ms", at.elapsed().as_secs_f32() * 1000.0);
                }
            } else if s.needs_mf() {
                crate::media::pcm_request(s); // 動画の音声 (Opus など) は裏でデコード
                audio_wait = true;
            }
        }
        // 開発用: KC_SIDEDEMO=1 で見た目確認用にサイドノーツを並べる
        let mut notes = notes;
        if std::env::var("KC_SIDEDEMO").is_ok() {
            notes.clear();
            for k in 0..8 {
                let t = 1.0 + k as f32 * 0.45;
                notes.push(Note { t, dur: 0.0, lane: if k % 2 == 0 { 0 } else { 5 }, done: false, holding: false, got: 0.0 });
                notes.push(Note { t: t + 0.2, dur: 0.0, lane: 1 + k % 4, done: false, holding: false, got: 0.0 });
                if k % 3 == 1 {
                    notes.push(Note { t: t + 0.3, dur: 0.0, lane: 6, done: false, holding: false, got: 0.0 });
                }
            }
            notes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        }
        let video = if s.has_video() && !editor { Video::open(s) } else { None };
        if std::env::var("KC_PROF").is_ok() {
            eprintln!("[prof] Play::new (video 開始まで) {:.0} ms", prof_t0.elapsed().as_secs_f32() * 1000.0);
        }
        Play {
            audio_wait,
            units,
            video,
            audio,
            started: None,
            song,
            diff,
            notes,
            clock: if std::env::var("KC_SEEK").is_ok() { -0.05 } else { -2.0 },
            end,
            score: 0.0,
            score_i: 0.0,
            combo: 0,
            max_combo: 0,
            combo_pop: 0.0,
            hp: 1.0,
            hp_show: 1.0,
            judged: 0,
            acc_sum: 0.0,
            judge: ("", CYAN),
            judge_t: 0.0,
            flash: [0.0; 6],
            held: [false; 6],
            roll: 0.0,
            roll_vel: 0.0,
            space_fx: 0.0,
            rumble: 0.0,
            rings: Vec::new(),
            intro: 0.0,
            shake: 0.0,
            grid_div: 1,
            n_perfect: 0,
            n_great: 0,
            n_good: 0,
            n_miss: 0,
            combo_rt: None,
            combo_drawn: 0,
            speed: crate::settings::note_speed(),
            beats_override: None,
            hits: if editor { crate::hitsound::HitSounds::none() } else { crate::hitsound::HitSounds::new() },
            paused: false,
            pause_sel: 0,
            cnt_n: 99,
            pause_at: None,
            resume_cd: 0.0,
            opts: None,
        }
    }

    /// ロングノーツの頭を押せる遅れの上限 (甘め: 長さの 4 割、最大 0.6 秒まで遅れて押してもよい)
    fn late_window(n: &Note) -> f32 {
        if n.dur > 0.0 {
            (n.dur * 0.4).clamp(WIN_MISS, 0.6)
        } else {
            WIN_MISS
        }
    }

    /// そのレーンのキーを押した: 窓内でいちばん早い未処理ノーツを判定する
    fn hit(&mut self, lane: usize) {
        let clock = self.clock;
        let mut best: Option<(usize, f32)> = None;
        for (i, n) in self.notes.iter().enumerate() {
            if n.done || n.holding || n.lane != lane {
                continue;
            }
            let e = clock - n.t;
            if e >= -WIN_MISS && e <= Self::late_window(n) {
                best = Some((i, e));
                break;
            }
            if n.t > clock + WIN_MISS {
                break;
            }
        }
        if let Some((i, e)) = best {
            if self.notes[i].dur > 0.0 {
                self.notes[i].holding = true; // ロングの頭: ここから押している間が数えられる
            } else {
                self.notes[i].done = true;
            }
            self.judge_note(lane, e);
            self.hits.play_lane(lane, 1.0);
        }
    }

    /// 判定の共通処理: 名前・色・精度・得点・ミスかどうか
    fn apply_grade(&mut self, name: &'static str, col: u32, acc: f32, pts: f32, miss: bool) {
        self.judge = (name, col);
        self.judge_t = 1.0;
        self.judged += 1;
        self.acc_sum += acc;
        match name {
            "PERFECT" => self.n_perfect += 1,
            "GREAT" => self.n_great += 1,
            "GOOD" => self.n_good += 1,
            _ => self.n_miss += 1,
        }
        let total = self.units.max(1.0);
        self.score += 1_000_000.0 / total * pts;
        if miss {
            if self.combo >= 20 {
                crate::sfx::play("combobreak");
            }
            self.combo = 0;
            self.hp = (self.hp - 0.04).max(0.0);
        } else {
            self.combo += 1;
            self.max_combo = self.max_combo.max(self.combo);
            self.combo_pop = 1.0;
            self.hp = (self.hp + 0.012).min(1.0);
        }
    }

    fn judge_note(&mut self, lane: usize, err: f32) {
        let a = err.abs();
        let (name, col, acc, pts) = if a <= 0.045 {
            ("PERFECT", CYAN, 1.0, 1.0)
        } else if a <= 0.09 {
            ("GREAT", NPINK, 0.8, 0.7)
        } else {
            ("GOOD", 0xffd166, 0.5, 0.4)
        };
        self.apply_grade(name, col, acc, pts, false);
        if lane < 6 {
            self.rings.push(Ring { lane, age: 0.0 });
        } else {
            self.rumble = 1.0; // SPACE ノーツを叩いたら地響き
            self.space_fx = 1.0;
        }
    }

    /// ロングノーツの終わりの判定: 押せていた割合で決める (9 割以上 PERFECT / 7 割 GREAT / 4 割 GOOD / それ未満 MISS)
    fn judge_tail(&mut self, lane: usize, ratio: f32) {
        let (name, col, acc, pts, miss) = if ratio >= 0.9 {
            ("PERFECT", CYAN, 1.0, 1.0, false)
        } else if ratio >= 0.7 {
            ("GREAT", NPINK, 0.8, 0.7, false)
        } else if ratio >= 0.4 {
            ("GOOD", 0xffd166, 0.5, 0.4, false)
        } else {
            ("MISS", 0xff5d73, 0.0, 0.0, true)
        };
        self.apply_grade(name, col, acc, pts, miss);
        if !miss {
            self.hits.play_lane(lane, 0.55);
            if lane < 6 {
                self.rings.push(Ring { lane, age: 0.0 });
            }
        } else {
            self.shake = 0.5;
        }
    }

    pub fn frame(&mut self, dt: f32, t: f64, songs: &[Song]) -> Option<Go> {
        let (w, h) = (screen_width(), screen_height());
        let s = &songs[self.song];
        let go = None;

        // 動画の音声 (Opus など) のデコード待ち
        if self.audio_wait {
            if let Some(pcm) = crate::media::pcm_get(s) {
                self.audio = Audio::from_pcm(&pcm);
                self.audio_wait = false;
            } else {
                draw_loading("音声を読み込んでいます", 1.0, 1.0);
                if is_key_pressed(KeyCode::Escape) {
                    return Some(Go::Select(self.song));
                }
                return None;
            }
        }

        // 開発用: KC_COMBO=<n> でコンボと判定表示を固定して見た目を確かめる
        if let Some(n) = std::env::var("KC_COMBO").ok().and_then(|v| v.parse::<u32>().ok()) {
            self.combo = n;
            self.judge = ("PERFECT", CYAN);
            self.judge_t = 1.0;
        }
        // 開発用: KC_PAUSE=1 で 開始直後に一時停止してみる
        if std::env::var("KC_PAUSE").is_ok() && self.started.is_some() && !self.paused && self.resume_cd <= 0.0 && self.opts.is_none() {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
                self.pause();
            }
        }
        // ゲームオプション (一時停止中に開いたもの)
        if let Some(o) = &mut self.opts {
            if o.frame(dt, t).is_some() {
                self.opts = None;
            }
            return None;
        }
        // 一時停止 / 再開前のカウントダウン
        if self.paused {
            return self.frame_paused(dt, t, songs);
        }
        if self.resume_cd > 0.0 {
            self.resume_cd -= dt;
            self.draw_all(s, w, h, t);
            draw_rectangle(0.0, 0.0, w, h, hex(0x000000, 0.9 * crate::settings::get().bg_dim as f32 / 100.0));
            glow_text_c(&((self.resume_cd.ceil() as i32).max(1)).to_string(), w * 0.5, h * 0.5, 140.0 * h / 720.0, hex(0xffffff, 0.95), 1.0);
            if self.resume_cd <= 0.0 {
                // 止めていた時間ぶん時計を進めて、音を再開する
                if let (Some(st), Some(pa)) = (self.started.as_mut(), self.pause_at.take()) {
                    *st += pa.elapsed();
                }
                self.pause_at = None;
                if self.started.is_some() {
                    if let Some(a) = &self.audio {
                        a.player.play();
                    }
                }
            }
            return None;
        }

        self.intro = damp(self.intro, 1.0, 4.0, dt);
        self.speed = crate::settings::note_speed();
        // 時計: カウントイン(-2s)中は dt で進め、0 になったら音声を再生して実時間に同期する
        if let Some(st) = self.started {
            self.clock = st.elapsed().as_secs_f32() - crate::settings::get().offset_ms as f32 / 1000.0;
        } else {
            self.clock += dt;
            if self.clock >= 0.0 {
                if let Some(a) = &self.audio {
                    a.player.play();
                }
                // 開発用: KC_SEEK=<sec> でその位置から始める (それ以前のノーツは消化済みにする)
                let seek: f32 = std::env::var("KC_SEEK").ok().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                self.started = Some(std::time::Instant::now() - std::time::Duration::from_secs_f32(seek));
                self.clock = seek;
                for n in self.notes.iter_mut() {
                    if n.t < seek - 0.3 {
                        n.done = true;
                    }
                }
            }
        }
        if self.clock < 0.0 {
            let n = (-self.clock).ceil() as i32;
            if n != self.cnt_n {
                self.cnt_n = n;
                crate::sfx::play(match n {
                    1 => "count1s",
                    2 => "count2s",
                    _ => "count3s",
                });
            }
        }
        if let Some(v) = &mut self.video {
            v.update(self.clock.max(0.0));
        }
        if self.clock > self.end {
            return Some(Go::Result(self.result_data()));
        }

        // ---- input
        for l in 0..6 {
            let down = is_key_down(keys()[l]);
            if is_key_pressed(keys()[l]) {
                self.flash[l] = 1.0;
                self.hit(l);
                // サイドレーン: カメラ回転のキック
                if l == 0 {
                    self.roll_vel -= 1.6;
                }
                if l == 5 {
                    self.roll_vel += 1.6;
                }
            }
            self.held[l] = down;
            self.flash[l] = damp(self.flash[l], if down { 0.55 } else { 0.0 }, if down { 30.0 } else { 7.0 }, dt).max(if is_key_pressed(keys()[l]) { 1.0 } else { 0.0 });
        }
        if is_key_pressed(KeyCode::Space) {
            self.hit(6);
            self.space_fx = 1.0;
            self.rumble = 1.0;
            self.shake = 0.5;
        }
        if is_key_pressed(KeyCode::Escape) {
            self.pause();
        }

        self.update_notes(dt);

        // ---- smooth state
        let target = (self.held[5] as i32 - self.held[0] as i32) as f32 * 0.14;
        // バネ + ダンパー: ちょっとオーバーシュートして「ぬるっ」と止まる
        self.roll_vel += (target - self.roll) * 140.0 * dt;
        self.roll_vel *= (-10.0 * dt).exp();
        self.roll += self.roll_vel * dt;
        self.score_i = damp(self.score_i, self.score, 10.0, dt);
        self.hp_show = damp(self.hp_show, self.hp, 8.0, dt);
        self.combo_pop = damp(self.combo_pop, 0.0, 12.0, dt);
        self.judge_t = damp(self.judge_t, 0.0, 2.2, dt);
        self.space_fx = damp(self.space_fx, 0.0, 6.0, dt);
        self.shake = damp(self.shake, 0.0, 9.0, dt);
        self.rumble = damp(self.rumble, 0.0, 2.6, dt);
        for r in self.rings.iter_mut() {
            r.age += dt * 3.2;
        }
        self.rings.retain(|r| r.age < 1.0);

        // ---- draw
        self.draw_all(s, w, h, t);

        go
    }

    fn camera(&self, beat: f32, t: f64) -> Camera3D {
        let ts = t as f32;
        let r = self.rumble;
        let rr = r * r; // 地響き: 最初に強く、尾を引いて減衰
        let thump = (-(1.0 - r) * 14.0).exp() * r; // 押した瞬間の沈み込み
        let q = Quat::from_axis_angle(Vec3::Z, self.roll + (ts * 23.0).sin() * 0.018 * rr);
        let sh = vec3(
            self.shake * (ts * 70.0).sin() * 0.05 + rr * ((ts * 27.0).sin() + 0.6 * (ts * 41.0).sin()) * 0.20,
            self.shake * (ts * 83.0).cos() * 0.05 + rr * ((ts * 31.0).cos() + 0.5 * (ts * 53.0).cos()) * 0.16 - thump * 0.55,
            rr * (ts * 19.0).sin() * 0.12,
        );
        let pos = q * vec3(0.0, 3.5, -6.2 + beat * 0.08) + sh;
        let target = q * vec3(0.0, 0.1, 4.6);
        let up = q * Vec3::Y;
        Camera3D {
            position: pos,
            target,
            up,
            fovy: (50.0f32 + beat * 0.8 + thump * 7.0).to_radians(),
            projection: Projection::Perspective,
            ..Default::default()
        }
    }

    fn draw_track(&self, s: &Song, beat: f32, cam: &Camera3D) {
        set_camera(cam);
        // 2D 背景が深度を書くので、3D 側は深度テストを切って描画順(奥→手前)で重ねる
        unsafe { get_internal_gl().quad_gl.depth_test(false) };

        let near = -6.0;
        let faded = |c: u32, a: f32| hex(c, a);
        const HW: f32 = 2.05; // メインの床の半幅
        // サイド (ONGEKI 風): 床と同じ高さの平らな帯 + 外側に立つガラスの壁
        const SIDE_GAP: f32 = 0.10;
        const SIDE_W: f32 = 0.95;

        // サイド面: メインの両脇に立ち上がる斜めの「床」。S は +x 側、L は -x 側 (3D が右手系で左右反転するため)
        // u: 0(床との境目) → 1(上端)
        let sfp = |sgn: f32, u: f32, z: f32, lift: f32| -> Vec3 { vec3(sgn * (HW + SIDE_GAP + SIDE_W * u), lift, z) };
        let sides: [(f32, usize); 2] = [(1.0, 0), (-1.0, 5)];

        // 床
        quad3(
            [vec3(-HW, 0.0, near), vec3(HW, 0.0, near), vec3(HW, 0.0, FAR), vec3(-HW, 0.0, FAR)],
            [hex(0x0a0620, 0.92), hex(0x0a0620, 0.92), hex(0x1a0b3a, 0.0), hex(0x1a0b3a, 0.0)],
        );
        // サイド面 (パネル・縁・押下ライト)
        for (sgn, l) in sides {
            let c = LANE_COL[l];
            let f = self.flash[l];
            quad3(
                [sfp(sgn, 0.0, near, 0.0), sfp(sgn, 0.0, FAR, 0.0), sfp(sgn, 1.0, FAR, 0.0), sfp(sgn, 1.0, near, 0.0)],
                [hex(0x2a2050, 0.34), hex(0x2a2050, 0.0), hex(c, 0.0), hex(c, 0.12 + 0.06 * beat)],
            );
            if f > 0.01 {
                quad3(
                    [sfp(sgn, 0.0, 0.0, 0.01), sfp(sgn, 0.0, 18.0, 0.01), sfp(sgn, 1.0, 18.0, 0.01), sfp(sgn, 1.0, 0.0, 0.01)],
                    [faded(c, 0.65 * f), faded(c, 0.0), faded(c, 0.0), faded(c, 0.65 * f)],
                );
            }
            // 床との境目 (白) と上端 (レーン色) の縁
            for (u, col, a) in [(0.0f32, 0xffffffu32, 0.9f32), (1.0, c, 0.9)] {
                let d = 0.035;
                quad3(
                    [sfp(sgn, u - d, near, 0.01), sfp(sgn, u + d, near, 0.01), sfp(sgn, u + d, FAR, 0.01), sfp(sgn, u - d, FAR, 0.01)],
                    [faded(col, a), faded(col, a), faded(col, 0.0), faded(col, 0.0)],
                );
            }
            // 外側の縁の線 (壁ではなく一本の光る線)
            {
                let xo = sgn * (HW + SIDE_GAP + SIDE_W);
                for (hw, a) in [(0.16f32, 0.18f32), (0.05, 0.55), (0.018, 1.0)] {
                    quad3(
                        [vec3(xo - hw, 0.02, near), vec3(xo + hw, 0.02, near), vec3(xo + hw, 0.02, FAR), vec3(xo - hw, 0.02, FAR)],
                        [faded(if hw < 0.03 { 0xffffff } else { c }, a), faded(if hw < 0.03 { 0xffffff } else { c }, a), faded(c, 0.0), faded(c, 0.0)],
                    );
                }
            }
        }
        // メインのレーン押下ライト (床)
        for l in 1..5 {
            let f = self.flash[l];
            if f > 0.01 {
                let (x0, x1) = (LANE_X[l] - LANE_HW[l], LANE_X[l] + LANE_HW[l]);
                let c = LANE_COL[l];
                quad3(
                    [vec3(x0, 0.004, 0.0), vec3(x1, 0.004, 0.0), vec3(x1, 0.004, 16.0), vec3(x0, 0.004, 16.0)],
                    [faded(c, 0.55 * f), faded(c, 0.55 * f), faded(c, 0.0), faded(c, 0.0)],
                );
            }
        }
        // レーン区切り線
        for x in [-2.0f32, -1.0, 0.0, 1.0, 2.0] {
            let a = if x.abs() > 1.5 { 0.8 } else { 0.45 };
            quad3(
                [vec3(x - 0.012, 0.008, near), vec3(x + 0.012, 0.008, near), vec3(x + 0.012, 0.008, FAR), vec3(x - 0.012, 0.008, FAR)],
                [faded(CYAN, a), faded(CYAN, a), faded(CYAN, 0.0), faded(CYAN, 0.0)],
            );
        }
        // ビートライン (床 + サイド面を横切る)
        // エディタで BPM・拍位置を変えているときは、その拍を使う
        let beat_src: &[f32] = self.beats_override.as_deref().unwrap_or(&s.beats);
        let beat_times: Vec<f32> = if beat_src.is_empty() {
            let bl = 60.0 / s.bpm as f32;
            let first = (self.clock / bl).ceil() as i32;
            (first..first + (FAR / self.speed / bl) as i32 + 2).map(|k| k as f32 * bl).collect()
        } else {
            let i = beat_src.partition_point(|b| *b < self.clock - 0.4);
            beat_src[i..].iter().take(40).cloned().collect()
        };
        let bts = beat_times;
        for (bi, bt) in bts.iter().cloned().enumerate() {
            let z = (bt - self.clock) * self.speed;
            if z < near || z > FAR {
                continue;
            }
            let a = (1.0 - z / FAR).powi(2) * 0.35;
            quad3(
                [vec3(-HW, 0.006, z - 0.02), vec3(HW, 0.006, z - 0.02), vec3(HW, 0.006, z + 0.02), vec3(-HW, 0.006, z + 0.02)],
                [hex(0xffffff, a); 4],
            );
            for (sgn, _) in sides {
                quad3(
                    [sfp(sgn, 0.0, z - 0.02, 0.006), sfp(sgn, 1.0, z - 0.02, 0.006), sfp(sgn, 1.0, z + 0.02, 0.006), sfp(sgn, 0.0, z + 0.02, 0.006)],
                    [hex(0xffffff, a * 0.8); 4],
                );
            }
            // エディタ: 拍をさらに分割する細い線 (スナップの目安)
            if self.grid_div > 1 {
                let next = bts.get(bi + 1).copied().unwrap_or(bt + 60.0 / s.bpm.max(1) as f32);
                for k in 1..self.grid_div {
                    let z2 = z + (next - bt) * self.speed * k as f32 / self.grid_div as f32;
                    if z2 < near || z2 > FAR {
                        continue;
                    }
                    let a2 = (1.0 - z2 / FAR).powi(2) * 0.18;
                    quad3(
                        [vec3(-HW, 0.006, z2 - 0.01), vec3(HW, 0.006, z2 - 0.01), vec3(HW, 0.006, z2 + 0.01), vec3(-HW, 0.006, z2 + 0.01)],
                        [hex(CYAN, a2); 4],
                    );
                }
            }
        }

        // コンボ: レーンの床に数字を貼る (ノーツの下)
        self.draw_combo_floor();
        // ロングノーツの帯 (頭より先に描いて、頭を上に重ねる)
        for n in self.notes.iter().rev() {
            if n.done || n.dur <= 0.0 || n.lane == 6 {
                continue;
            }
            let zh = if n.holding { 0.0 } else { (n.t - self.clock) * self.speed };
            let zt = (n.t + n.dur - self.clock) * self.speed;
            if zt < -0.5 || zh > FAR {
                continue;
            }
            let (z0, z1) = (zh.max(-0.3), zt.min(FAR));
            let l = n.lane;
            let fade = (1.0 - zh.max(0.0) / FAR).clamp(0.0, 1.0).powf(0.6);
            // 押している間は明るく脈打ち、離している間は暗め (消えずに残る)
            let glow = if n.holding && self.held[n.lane] { 0.75 + 0.25 * (self.clock * 18.0).sin().abs() } else if n.holding { 0.32 } else { 0.5 };
            let side = l == 0 || l == 5;
            let col = if side { NYELLOW } else { LANE_COL[l] };
            let cc = hex(col, 1.0);
            let bright = mix(cc, WHITE, 0.55);
            if side {
                let sgn = if l == 0 { 1.0 } else { -1.0 };
                let (u0, u1) = (0.12f32, 0.88f32);
                quad3(
                    [sfp(sgn, u0, z0, 0.04), sfp(sgn, u1, z0, 0.04), sfp(sgn, u1, z1, 0.04), sfp(sgn, u0, z1, 0.04)],
                    [with_a(bright, glow * fade), with_a(bright, glow * fade), with_a(cc, 0.55 * glow * fade), with_a(cc, 0.55 * glow * fade)],
                );
                for u in [u0, u1] {
                    quad3(
                        [sfp(sgn, u - 0.03, z0, 0.05), sfp(sgn, u + 0.03, z0, 0.05), sfp(sgn, u + 0.03, z1, 0.05), sfp(sgn, u - 0.03, z1, 0.05)],
                        [hex(0xffffff, 0.9 * fade); 4],
                    );
                }
                if zt <= FAR {
                    quad3(
                        [sfp(sgn, u0, z1 - 0.08, 0.06), sfp(sgn, u1, z1 - 0.08, 0.06), sfp(sgn, u1, z1 + 0.08, 0.06), sfp(sgn, u0, z1 + 0.08, 0.06)],
                        [hex(0xffffff, 0.95 * fade); 4],
                    );
                }
            } else {
                let (x0, x1) = (LANE_X[l] - LANE_HW[l] + 0.12, LANE_X[l] + LANE_HW[l] - 0.12);
                quad3(
                    [vec3(x0 - 0.1, 0.014, z0), vec3(x1 + 0.1, 0.014, z0), vec3(x1 + 0.1, 0.014, z1), vec3(x0 - 0.1, 0.014, z1)],
                    [with_a(cc, 0.28 * fade); 4],
                );
                quad3(
                    [vec3(x0, 0.03, z0), vec3(x1, 0.03, z0), vec3(x1, 0.03, z1), vec3(x0, 0.03, z1)],
                    [with_a(bright, glow * fade), with_a(bright, glow * fade), with_a(cc, 0.55 * glow * fade), with_a(cc, 0.55 * glow * fade)],
                );
                for x in [x0, x1] {
                    quad3(
                        [vec3(x - 0.025, 0.035, z0), vec3(x + 0.025, 0.035, z0), vec3(x + 0.025, 0.035, z1), vec3(x - 0.025, 0.035, z1)],
                        [hex(0xffffff, 0.9 * fade); 4],
                    );
                }
                if zt <= FAR {
                    quad3(
                        [vec3(x0, 0.04, z1 - 0.08), vec3(x1, 0.04, z1 - 0.08), vec3(x1, 0.04, z1 + 0.08), vec3(x0, 0.04, z1 + 0.08)],
                        [hex(0xffffff, 0.95 * fade); 4],
                    );
                }
            }
        }

        // ノーツ (奥→手前)
        for n in self.notes.iter().rev() {
            if n.done {
                continue;
            }
            let z = if n.holding { 0.0 } else { (n.t - self.clock) * self.speed };
            if z > FAR || z < -3.0 {
                continue;
            }
            let fade = (1.0 - z / FAR).clamp(0.0, 1.0).powf(0.6);
            if n.lane == 6 {
                // SPACE ノーツ: 床とサイド面を貫く全幅の壁。叩くと地響き
                let pk = hex(SPACE_GREEN, 1.0);
                quad3(
                    [vec3(-HW - 0.2, 0.012, z -  0.5), vec3(HW + 0.2, 0.012, z - 0.5), vec3(HW + 0.2, 0.012, z + 0.5), vec3(-HW - 0.2, 0.012, z + 0.5)],
                    [with_a(pk, 0.28 * fade); 4],
                );
                for (sgn, _) in sides {
                    quad3(
                        [sfp(sgn, 0.0, z - 0.12, 0.02), sfp(sgn, 1.0, z - 0.12, 0.02), sfp(sgn, 1.0, z + 0.12, 0.02), sfp(sgn, 0.0, z + 0.12, 0.02)],
                        [with_a(mix(pk, WHITE, 0.4), 0.95 * fade); 4],
                    );
                }
                box3(-HW, HW, 0.16, z - 0.13, z + 0.13, 0.0, with_a(mix(pk, WHITE, 0.55), 0.97 * fade), with_a(pk, 0.97 * fade), Color::new(0.0, 0.0, 0.0, 0.0), hex(0xffffff, 0.95 * fade));
                continue;
            }
            let l = n.lane;
            let c = LANE_COL[l];
            if l == 0 || l == 5 {
                // サイドノーツ: 黄色の縦ノーツ。外側の縁に立ち、内側へ (左は右へ・右は左へ) ほわんと光がにじむ
                let sgn = if l == 0 { 1.0 } else { -1.0 };
                let xo = sgn * (HW + SIDE_GAP + SIDE_W); // 外側の縁
                let xin = |d: f32| xo - sgn * d; // 外側から内側へ d
                let yel = hex(NYELLOW, 1.0);
                let nh = 1.05; // ノーツの高さ
                // ほわんとした光 (縦の面): 外側が濃く、内側へ消える
                quad3(
                    [vec3(xo, 0.0, z), vec3(xin(1.6), 0.0, z), vec3(xin(1.6), nh * 1.1, z), vec3(xo, nh * 1.1, z)],
                    [with_a(yel, 0.50 * fade), with_a(yel, 0.0), with_a(yel, 0.0), with_a(yel, 0.14 * fade)],
                );
                // 本体 (縦の面): 下が濃い黄色、上が明るい
                let core = with_a(yel, 0.98 * fade);
                let top = with_a(mix(yel, WHITE, 0.6), 0.98 * fade);
                quad3(
                    [vec3(xo, 0.0, z), vec3(xin(0.42), 0.0, z), vec3(xin(0.42), nh, z), vec3(xo, nh, z)],
                    [core, with_a(core, 0.55 * fade), with_a(top, 0.55 * fade), top],
                );
                // 手前の縁取り (縦の白い線)
                quad3(
                    [vec3(xo, 0.0, z - 0.035), vec3(xo - sgn * 0.05, 0.0, z - 0.035), vec3(xo - sgn * 0.05, nh, z - 0.035), vec3(xo, nh, z - 0.035)],
                    [hex(0xffffff, 0.95 * fade); 4],
                );
                continue;
            }
            let (x0, x1) = (LANE_X[l] - LANE_HW[l] + 0.03, LANE_X[l] + LANE_HW[l] - 0.03);
            let len = 0.24;
            // グロー
            quad3(
                [vec3(x0 - 0.12, 0.012, z - len * 1.8), vec3(x1 + 0.12, 0.012, z - len * 1.8), vec3(x1 + 0.12, 0.012, z + len * 1.8), vec3(x0 - 0.12, 0.012, z + len * 1.8)],
                [faded(c, 0.22 * fade); 4],
            );
            // 本体
            quad3(
                [vec3(x0, 0.03, z - len), vec3(x1, 0.03, z - len), vec3(x1, 0.03, z + len), vec3(x0, 0.03, z + len)],
                [faded(c, 0.95 * fade), faded(c, 0.95 * fade), mix(faded(c, 1.0), hex(0xffffff, 1.0), 0.65).into_fade(fade), mix(faded(c, 1.0), hex(0xffffff, 1.0), 0.65).into_fade(fade)],
            );
            // ハイライト芯
            quad3(
                [vec3(x0 + 0.05, 0.05, z - 0.03), vec3(x1 - 0.05, 0.05, z - 0.03), vec3(x1 - 0.05, 0.05, z + 0.03), vec3(x0 + 0.05, 0.05, z + 0.03)],
                [hex(0xffffff, 0.95 * fade); 4],
            );
        }

        // ヒットライン (床 + サイド面)
        quad3(
            [vec3(-HW, 0.022, -0.5), vec3(HW, 0.022, -0.5), vec3(HW, 0.022, 0.0), vec3(-HW, 0.022, 0.0)],
            [hex(CYAN, 0.0), hex(CYAN, 0.0), hex(CYAN, 0.35 + 0.2 * beat), hex(CYAN, 0.35 + 0.2 * beat)],
        );
        quad3(
            [vec3(-HW, 0.025, -0.045), vec3(HW, 0.025, -0.045), vec3(HW, 0.025, 0.045), vec3(-HW, 0.025, 0.045)],
            [hex(0xffffff, 1.0); 4],
        );
        for (sgn, l) in sides {
            let c = LANE_COL[l];
            quad3(
                [sfp(sgn, 0.0, -0.4, 0.02), sfp(sgn, 1.0, -0.4, 0.02), sfp(sgn, 1.0, 0.0, 0.02), sfp(sgn, 0.0, 0.0, 0.02)],
                [faded(c, 0.0), faded(c, 0.0), faded(c, 0.4 + 0.2 * beat), faded(c, 0.4 + 0.2 * beat)],
            );
            quad3(
                [sfp(sgn, 0.0, -0.045, 0.03), sfp(sgn, 1.0, -0.045, 0.03), sfp(sgn, 1.0, 0.045, 0.03), sfp(sgn, 0.0, 0.045, 0.03)],
                [hex(0xffffff, 1.0); 4],
            );
        }
        // SPACE: 地響き。ヒットラインから奥へ衝撃波が3発走る + 床が一瞬ふくらんで光る
        if self.space_fx > 0.01 {
            let e = 1.0 - self.space_fx;
            let fa = 0.35 * self.space_fx.powi(2);
            quad3(
                [vec3(-HW, 0.01, 0.0), vec3(HW, 0.01, 0.0), vec3(HW, 0.01, 30.0), vec3(-HW, 0.01, 30.0)],
                [hex(SPACE_GREEN, fa), hex(SPACE_GREEN, fa), hex(SPACE_GREEN, 0.0), hex(SPACE_GREEN, 0.0)],
            );
            for (sgn, _) in sides {
                quad3(
                    [sfp(sgn, 0.0, 0.0, 0.02), sfp(sgn, 1.0, 0.0, 0.02), sfp(sgn, 1.0, 30.0, 0.02), sfp(sgn, 0.0, 30.0, 0.02)],
                    [hex(SPACE_GREEN, fa), hex(SPACE_GREEN, fa), hex(SPACE_GREEN, 0.0), hex(SPACE_GREEN, 0.0)],
                );
            }
            for k in 0..3 {
                let ee = (e * 1.6 - k as f32 * 0.18).clamp(0.0, 1.0);
                if ee <= 0.0 || ee >= 1.0 {
                    continue;
                }
                let z = ee * 34.0;
                let a = (1.0 - ee).powi(2);
                let th = 0.18 + 0.25 * (1.0 - ee);
                quad3(
                    [vec3(-HW, 0.04, z - th), vec3(HW, 0.04, z - th), vec3(HW, 0.04, z + th), vec3(-HW, 0.04, z + th)],
                    [hex(0xffffff, a); 4],
                );
                for (sgn, _) in sides {
                    quad3(
                        [sfp(sgn, 0.0, z - th, 0.03), sfp(sgn, 1.0, z - th, 0.03), sfp(sgn, 1.0, z + th, 0.03), sfp(sgn, 0.0, z + th, 0.03)],
                        [hex(0xffffff, a); 4],
                    );
                }
                // 波の立ち上がり (低い壁)
                quad3(
                    [vec3(-HW, 0.0, z), vec3(HW, 0.0, z), vec3(HW, 0.6 * a, z), vec3(-HW, 0.6 * a, z)],
                    [hex(SPACE_GREEN, 0.6 * a), hex(SPACE_GREEN, 0.6 * a), hex(SPACE_GREEN, 0.0), hex(SPACE_GREEN, 0.0)],
                );
            }
        }

        // 押下ビーム (メインレーンのみ。サイドはサイド面そのものが光る)
        for l in 1..5 {
            let f = self.flash[l];
            if f < 0.01 {
                continue;
            }
            let (x0, x1) = (LANE_X[l] - LANE_HW[l], LANE_X[l] + LANE_HW[l]);
            let c = LANE_COL[l];
            quad3(
                [vec3(x0, 0.0, 0.03), vec3(x1, 0.0, 0.03), vec3(x1, 2.6, 0.03), vec3(x0, 2.6, 0.03)],
                [faded(c, 0.7 * f), faded(c, 0.7 * f), faded(c, 0.0), faded(c, 0.0)],
            );
        }
        // ヒットリング
        for r in &self.rings {
            let l = r.lane;
            let e = r.age;
            let a = (1.0 - e).powi(2);
            let z = 0.1 + e * 0.9;
            if l == 0 || l == 5 {
                let sgn = if l == 0 { 1.0 } else { -1.0 };
                quad3(
                    [sfp(sgn, 0.0, -z, 0.04), sfp(sgn, 1.0, -z, 0.04), sfp(sgn, 1.0, z, 0.04), sfp(sgn, 0.0, z, 0.04)],
                    [hex(0xffffff, 0.5 * a); 4],
                );
                continue;
            }
            let hw = LANE_HW[l] * (1.0 + e * 0.9);
            quad3(
                [vec3(LANE_X[l] - hw, 0.05, -z), vec3(LANE_X[l] + hw, 0.05, -z), vec3(LANE_X[l] + hw, 0.05, z), vec3(LANE_X[l] - hw, 0.05, z)],
                [hex(0xffffff, 0.5 * a); 4],
            );
        }
    }

    fn draw_hud(&self, s: &Song, w: f32, h: f32, _t: f64, beat: f32, cam: &Camera3D) {
        let u = h / 720.0;
        let d = &s.diffs[self.diff];
        let c = hex(s.color, 1.0);
        let proj = |x: f32, y: f32, z: f32| -> (f32, f32) {
            let v = cam.matrix() * vec4(x, y, z, 1.0);
            ((v.x / v.w * 0.5 + 0.5) * w, (0.5 - v.y / v.w * 0.5) * h)
        };

        // ---- 進行バー (最上部)
        let prog = (self.clock / self.end).clamp(0.0, 1.0);
        draw_rectangle(0.0, 0.0, w, 4.0 * u, hex(0xffffff, 0.10));
        grad_rect_h(0.0, 0.0, (w * prog).max(1.0), 4.0 * u, hex(NPINK, 1.0), hex(CYAN, 1.0));

        // ---- 左上: 曲の情報 (ジャケット + 曲名 + アーティスト + 難易度)
        let (px, py, pw, ph) = (-18.0 * u, 12.0 * u, 540.0 * u, 92.0 * u);
        slant_grad(px, py, pw, ph, 16.0 * u, hex(0x0a0510, 0.88), hex(0x1a0f24, 0.70));
        slant_outline(px, py, pw, ph, 16.0 * u, 1.2, with_a(c, 0.55));
        draw_rectangle(px + 16.0 * u, py + ph - 3.0 * u, 120.0 * u, 3.0 * u, hex(NPINK, 1.0));
        let jx = 28.0 * u;
        let js = 68.0 * u;
        if let Some(tex) = &s.cover {
            rrect_tex(tex, jx, py + 12.0 * u, js, js, 6.0 * u, cover_uv(tex, js, js), WHITE);
        } else {
            rrect(jx, py + 12.0 * u, js, js, 6.0 * u, with_a(c, 0.35));
        }
        rrect_line(jx, py + 12.0 * u, js, js, 6.0 * u, 1.4, hex(0xffffff, 0.45));
        let tx = jx + js + 16.0 * u;
        text_fit_l(&s.title, tx, py + 34.0 * u, 22.0 * u, pw - (tx + 40.0 * u), WHITE);
        text_l(&s.artist, tx, py + 53.0 * u, 12.5 * u, hex(0xffffff, 0.62));
        slant(tx, py + 62.0 * u, 76.0 * u, 20.0 * u, 6.0 * u, hex(d.color, 1.0));
        star(tx + 15.0 * u, py + 72.0 * u, 6.0 * u, hex(0x2a1330, 1.0));
        text_l(&d.level.to_string(), tx + 28.0 * u, py + 77.0 * u, 13.0 * u, hex(0x2a1330, 1.0));
        text_l(d.name, tx + 90.0 * u, py + 77.0 * u, 13.0 * u, hex(0xffffff, 0.85));
        text_r(&format!("SPEED {:.1}", crate::settings::get().speed10 as f32 / 10.0), px + pw - 36.0 * u, py + 77.0 * u, 11.0 * u, hex(0xffffff, 0.5));

        // ---- 左: ライフゲージ (細長い斜めのバー + %)
        {
            let (gx, gy, gw, gh) = (-6.0 * u, py + ph + 8.0 * u, 470.0 * u, 14.0 * u);
            slant(gx, gy, gw, gh, 8.0 * u, hex(0x0a0510, 0.80));
            let hp_col = if self.hp_show > 0.3 { mix(hex(CYAN, 1.0), hex(NPINK, 1.0), 1.0 - self.hp_show) } else { hex(0xff5d73, 1.0) };
            let fw = ((gw - 6.0 * u) * self.hp_show).max(10.0 * u);
            slant_grad(gx + 3.0 * u, gy + 3.0 * u, fw, gh - 6.0 * u, 5.0 * u, hp_col, mix(hp_col, WHITE, 0.6));
            text_l("LIFE", 16.0 * u, gy + gh + 14.0 * u, 10.5 * u, hex(0xffffff, 0.55));
            text_r(&format!("{:.0}%", self.hp_show * 100.0), gx + gw - 6.0 * u, gy + gh + 14.0 * u, 12.0 * u, hex(0xffffff, 0.85));
        }

        // ---- 右上: スコア (大きな数字) + 精度 + 判定の数
        let (rx, rw) = (w - 560.0 * u + 18.0 * u, 560.0 * u);
        slant_grad(rx, py, rw, ph, 16.0 * u, hex(0x1a0f24, 0.70), hex(0x0a0510, 0.88));
        slant_outline(rx, py, rw, ph, 16.0 * u, 1.2, with_a(hex(NPINK, 1.0), 0.55));
        draw_rectangle(rx + rw - 136.0 * u, py + ph - 3.0 * u, 120.0 * u, 3.0 * u, hex(CYAN, 1.0));
        text_l("SCORE", rx + 40.0 * u, py + 22.0 * u, 10.5 * u, hex(0xffffff, 0.55));
        text_r(&format!("{:07}", self.score_i.round() as u32), rx + rw - 34.0 * u, py + 58.0 * u, 50.0 * u, WHITE);
        let acc = if self.judged == 0 { 100.0 } else { self.acc_sum / self.judged as f32 * 100.0 };
        text_l("ACC", rx + 40.0 * u, py + 80.0 * u, 10.5 * u, hex(0xffffff, 0.55));
        text_l(&format!("{:.2}%", acc), rx + 76.0 * u, py + 81.0 * u, 16.0 * u, hex(CYAN, 0.95));
        let cnt = [(self.n_perfect, CYAN), (self.n_great, NPINK), (self.n_good, 0xffd166), (self.n_miss, 0xff5d73)];
        for (i, (n, col)) in cnt.iter().enumerate() {
            let x = rx + rw - 36.0 * u - (3 - i) as f32 * 62.0 * u;
            draw_circle(x - 40.0 * u, py + 77.0 * u, 3.2 * u, hex(*col, 1.0));
            text_r(&n.to_string(), x, py + 81.0 * u, 12.5 * u, hex(0xffffff, 0.85));
        }
        // 最大コンボ (右のゲージの下)
        text_r(&format!("MAX COMBO {}", self.max_combo), w - 26.0 * u, py + ph + 24.0 * u, 11.0 * u, hex(0xffffff, 0.55));

        // ---- 判定テキスト: ヒットラインのすぐ上 (カメラに合わせて位置が動く)
        if self.judge_t > 0.02 && !self.judge.0.is_empty() && crate::settings::get().show_judge {
            let e = 1.0 - self.judge_t;
            let pop = 1.0 + 0.3 * (1.0 - (e * 6.0).min(1.0));
            let a = self.judge_t.min(1.0).powf(0.6);
            let (jx, jy) = proj(0.0, 0.0, COMBO_Z0 + COMBO_DEPTH);
            glow_text_c(self.judge.0, jx, jy - 16.0 * u, 36.0 * u * pop, hex(self.judge.1, a), 1.0);
        }

        let names: Vec<&str> = crate::settings::get().keys.iter().map(|k| crate::settings::key_name(*k)).collect();
        // ---- 開始の瞬間: レーンにキー割り当てをうっすら出す (カウントインの間は濃く、始まって 2.5 秒で消える)
        if crate::settings::get().show_keys {
            let a = if self.clock < 0.0 { 1.0 } else { (1.0 - self.clock / 2.5).clamp(0.0, 1.0) };
            if a > 0.01 {
                for l in 0..6 {
                    let (kx, ky) = proj(LANE_X[l], 0.0, 2.4);
                    text_c(names[l], kx, ky + 14.0 * u, 44.0 * u, with_a(mix(hex(LANE_COL[l], 1.0), hex(0xffffff, 1.0), 0.55), 0.40 * a));
                }
            }
        }

        // ---- カウントイン
        if self.clock < 0.0 {
            let n = (-self.clock).ceil() as i32;
            glow_text_c(&n.to_string(), w * 0.5, h * 0.42, 120.0 * u, hex(0xffffff, 0.9), 1.0);
        }
        let _ = beat;
        text_l("ESC: ポーズ", 20.0 * u, h - 14.0 * u, 13.0 * u, hex(0xffffff, 0.35));
    }
}

trait IntoFade {
    fn into_fade(self, f: f32) -> Color;
}
impl IntoFade for Color {
    fn into_fade(self, f: f32) -> Color {
        Color { a: self.a * f, ..self }
    }
}

/// 立体の箱 (床から高さ h)。奥→手前の順で描く: 見える側面 → 天面 → 正面(手前)。
/// inner = 見える側面の x 座標 (カメラ側を向く面)。side の alpha が 0 なら側面は描かない
fn box3(x0: f32, x1: f32, h: f32, z0: f32, z1: f32, inner: f32, top: Color, front: Color, side: Color, edge: Color) {
    if side.a > 0.0 {
        quad3(
            [vec3(inner, 0.0, z0), vec3(inner, 0.0, z1), vec3(inner, h, z1), vec3(inner, h, z0)],
            [side, side, mix(side, top, 0.3), mix(side, top, 0.3)],
        );
    }
    // 天面 (手前が明るい)
    quad3(
        [vec3(x0, h, z1), vec3(x1, h, z1), vec3(x1, h, z0), vec3(x0, h, z0)],
        [mix(top, front, 0.35), mix(top, front, 0.35), top, top],
    );
    // 正面 (下ほど濃く)
    quad3(
        [vec3(x0, 0.0, z0), vec3(x1, 0.0, z0), vec3(x1, h, z0), vec3(x0, h, z0)],
        [mix(front, Color::new(0.05, 0.02, 0.1, front.a), 0.35), mix(front, Color::new(0.05, 0.02, 0.1, front.a), 0.35), front, front],
    );
    // エッジのハイライト (正面上辺 + 左右の縦)
    let t = 0.035;
    quad3([vec3(x0, h - t, z0 - 0.002), vec3(x1, h - t, z0 - 0.002), vec3(x1, h, z0 - 0.002), vec3(x0, h, z0 - 0.002)], [edge; 4]);
    quad3([vec3(x0, 0.0, z0 - 0.002), vec3(x0 + t, 0.0, z0 - 0.002), vec3(x0 + t, h, z0 - 0.002), vec3(x0, h, z0 - 0.002)], [with_a(edge, edge.a * 0.7); 4]);
    quad3([vec3(x1 - t, 0.0, z0 - 0.002), vec3(x1, 0.0, z0 - 0.002), vec3(x1, h, z0 - 0.002), vec3(x1 - t, h, z0 - 0.002)], [with_a(edge, edge.a * 0.7); 4]);
}

// ---------------------------------------------------------------- エディタから使う入口
impl Play {
    /// エディタ: 時計・ノーツ・分割数を渡す
    pub fn set_view(&mut self, clock: f32, notes: &[ChartNote], div: u32) {
        self.clock = clock;
        self.grid_div = div;
        self.notes.clear();
        for n in notes {
            self.notes.push(Note { t: n.t, dur: n.dur, lane: n.lane as usize, done: false, holding: false, got: 0.0 });
        }
    }

    /// エディタ: キーを押したときの光 (SPACE は地響き)
    pub fn press_flash(&mut self, lane: usize) {
        if lane < 6 {
            self.flash[lane] = 1.0;
            if lane == 0 {
                self.roll_vel -= 5.5;
            }
            if lane == 5 {
                self.roll_vel += 5.5;
            }
        } else {
            self.space_fx = 1.0;
            self.rumble = 1.0;
        }
    }

    pub fn set_held(&mut self, lane: usize, down: bool) {
        if lane < 6 {
            self.held[lane] = down;
        }
    }

    /// エディタ: 光・カメラの揺れの減衰 (play の frame と同じ動き)
    pub fn tick_visual(&mut self, dt: f32) {
        for l in 0..6 {
            let target = if self.held[l] { 0.55 } else { 0.0 };
            self.flash[l] = damp(self.flash[l], target, if self.held[l] { 30.0 } else { 7.0 }, dt).max(if self.flash[l] > 0.99 { 0.99 } else { 0.0 });
        }
        let target = (self.held[5] as i32 - self.held[0] as i32) as f32 * 0.42;
        self.roll_vel += (target - self.roll) * 140.0 * dt;
        self.roll_vel *= (-10.0 * dt).exp();
        self.roll += self.roll_vel * dt;
        self.space_fx = damp(self.space_fx, 0.0, 6.0, dt);
        self.rumble = damp(self.rumble, 0.0, 2.6, dt);
        self.shake = damp(self.shake, 0.0, 9.0, dt);
    }

    /// 3D のハイウェイだけを描く (背景・HUD はエディタ側)
    pub fn render_scene(&self, s: &Song, beat: f32, t: f64) {
        let cam = self.camera(beat, t);
        self.draw_track(s, beat, &cam);
        set_default_camera();
    }
}

impl Play {
    /// 背景・3D ハイウェイ・HUD を描く (一時停止中も、止まった状態のままこれで描く)
    fn draw_all(&mut self, s: &Song, w: f32, h: f32, t: f64) {
        self.update_combo_tex();
        // 拍の鼓動: 実曲は譜面ファイルの実際の拍位置に同期、デモ曲は BPM から
        let beat = if self.paused {
            0.0
        } else if s.beats.is_empty() {
            pulse(t, s.bpm as f64)
        } else {
            let i = s.beats.partition_point(|b| *b <= self.clock);
            if i == 0 || i >= s.beats.len() {
                0.0
            } else {
                let p = (self.clock - s.beats[i - 1]) / (s.beats[i] - s.beats[i - 1]);
                (1.0 - p).powi(3)
            }
        };
        // 背景: 動画 → カバー画像 → 既定の背景 の順で使う。どれも暗くして 3D を見やすくする
        let bg_tex = self.video.as_ref().and_then(|v| v.tex.clone()).or_else(|| crate::data::cover_full(s));
        if let Some(tex) = bg_tex {
            clear_background(BLACK);
            draw_cover(&tex, 0.0, 0.0, w, h, Color::new(0.62, 0.62, 0.66, 1.0));
            draw_rectangle(0.0, 0.0, w, h, hex(0x05030a, 0.15 + 0.85 * crate::settings::get().bg_dim as f32 / 100.0));
            grad_rect(0.0, 0.0, w, h * 0.3, hex(0x05030a, 0.55), hex(0x05030a, 0.0));
            grad_rect(0.0, h * 0.7, w, h * 0.3, hex(0x05030a, 0.0), hex(0x05030a, 0.55));
        } else {
            background(t, beat, hex(0xf783ac, 1.0));
            draw_rectangle(0.0, 0.0, w, h, hex(0x000000, 0.9 * crate::settings::get().bg_dim as f32 / 100.0));
        }
        let cam = self.camera(beat, t);
        self.draw_track(s, beat, &cam);
        set_default_camera();
        self.draw_hud(s, w, h, t, beat, &cam);
    }
}

// ---------------------------------------------------------------- 一時停止
const PAUSE_ITEMS: [(&str, &str); 4] = [("再開", "RESUME"), ("やり直し", "RETRY"), ("ゲームオプション", "OPTIONS"), ("やめる", "QUIT")];

impl Play {
    fn pause(&mut self) {
        self.paused = true;
        // 地響き・画面の揺れはその場で止める (ポーズ中は更新されないので、残ると揺れ続けてしまう)
        self.rumble = 0.0;
        self.shake = 0.0;
        self.space_fx = 0.0;
        self.pause_sel = 0;
        self.pause_at = Some(std::time::Instant::now());
        if let Some(a) = &self.audio {
            a.player.pause();
        }
        // 押しっぱなしのキーは離した扱いにする
        self.held = [false; 6];
    }

    fn frame_paused(&mut self, dt: f32, t: f64, songs: &[Song]) -> Option<Go> {
        let prev_sel = self.pause_sel;
        let (w, h) = (screen_width(), screen_height());
        let u = h / 720.0;
        let s = &songs[self.song];
        let mut go = None;
        self.intro = damp(self.intro, 1.0, 8.0, dt);

        // 入力
        if is_key_pressed(KeyCode::Escape) {
            self.paused = false;
            self.resume_cd = 2.0;
            return None;
        }
        if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::F) {
            self.pause_sel = (self.pause_sel + PAUSE_ITEMS.len() - 1) % PAUSE_ITEMS.len();
        }
        if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::J) {
            self.pause_sel = (self.pause_sel + 1) % PAUSE_ITEMS.len();
        }
        let mut chosen = None;
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            chosen = Some(self.pause_sel);
        }

        // 描画: 止まった画面 + 暗幕 + メニュー
        self.draw_all(s, w, h, t);
        draw_rectangle(0.0, 0.0, w, h, hex(0x05030a, 0.62));
        let a = smooth(self.intro);
        let pw = 340.0 * u;
        let px = (w - pw) * 0.5;
        text_c("PAUSE", w * 0.5, h * 0.5 - 140.0 * u, 40.0 * u, hex(0xffffff, a));
        text_c("一時停止", w * 0.5, h * 0.5 - 112.0 * u, 14.0 * u, hex(NPINK, a));
        let (mx, my) = crate::gfx::ui::mouse_position();
        for (i, (jp, en)) in PAUSE_ITEMS.iter().enumerate() {
            let y = h * 0.5 - 80.0 * u + i as f32 * 60.0 * u;
            let bh = 46.0 * u;
            let hover = Rect::new(px, y, pw, bh).contains(vec2(mx, my));
            if hover && crate::gfx::ui::mouse_delta_position().length() > 0.0 {
                self.pause_sel = i;
            }
            if hover && crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
                chosen = Some(i);
            }
            let on = i == self.pause_sel;
            let (cl, cr) = if on { (hex(NPINK, 1.0), hex(NVIOLET, 1.0)) } else { (hex(0x1b1322, 0.9), hex(0x1b1322, 0.7)) };
            let x = px + if on { 14.0 * u } else { 0.0 };
            let sk = 12.0 * u;
            slant_grad(x, y, pw, bh, sk, with_a(cl, a * cl.a), with_a(cr, a * cr.a));
            slant_outline(x, y, pw, bh, sk, 1.0 + on as i32 as f32, hex(0xffffff, (0.14 + 0.7 * on as i32 as f32) * a));
            let tc = if on { hex(0x2a1330, 1.0) } else { hex(0xffffff, 1.0) };
            let (ix, iy) = (x + 38.0 * u, y + bh * 0.5);
            let ic = with_a(tc, a);
            match i {
                0 => icon_play(ix, iy, 8.0 * u, ic),
                1 => icon_shuffle(ix, iy, 8.0 * u, ic),
                2 => icon_gear(ix, iy, 8.0 * u, ic),
                _ => icon_back(ix, iy, 8.0 * u, ic),
            }
            text_l(jp, x + 62.0 * u, y + bh * 0.5 + 6.0 * u, 18.0 * u, with_a(tc, a));
            text_r(en, x + pw - 26.0 * u, y + bh * 0.5 + 4.0 * u, 11.0 * u, with_a(tc, 0.6 * a));
        }

        if self.pause_sel != prev_sel {
            crate::sfx::play("pause-hover");
        }
        if let Some(i) = chosen {
            crate::sfx::play(["pause-continue-click", "pause-retry-click", "click-short-confirm", "pause-back-click"][i.min(3)]);
        }
        match chosen {
            Some(0) => {
                self.paused = false;
                self.resume_cd = 2.0;
            }
            Some(1) => {
                *self = Play::new(self.song, self.diff, songs);
                return None;
            }
            Some(2) => self.opts = Some(crate::settings_screen::SettingsScreen::new_standalone()),
            Some(_) => {
                go = Some(if self.clock > 3.0 { Go::SelectResume(self.song, self.clock) } else { Go::Select(self.song) });
            }
            None => {}
        }
        go
    }
}

impl Play {
    /// エディタ: 編集中の拍位置を渡す (None なら曲データの拍を使う)
    pub fn set_beats(&mut self, beats: Option<Vec<f32>>) {
        self.beats_override = beats;
    }
}

impl Play {
    /// ロングノーツの進行と、見逃し (ミス) の判定。毎フレーム呼ぶ
    fn update_notes(&mut self, dt: f32) {
        // ロングノーツ: 頭を押したあと、キーを押している時間を数える。途中で離しても消えず、
        // 終わりまで来た時点で「押せていた割合」を判定する (9 割以上 PERFECT)。離したあとにまた押せば続きが数えられる
        let clock = self.clock;
        let mut finished: Vec<(usize, f32)> = Vec::new();
        for n in self.notes.iter_mut() {
            if !n.holding || n.done {
                continue;
            }
            let end = n.t + n.dur;
            if self.held[n.lane] && clock <= end {
                n.got = (n.got + dt).min(n.dur);
                self.flash[n.lane] = self.flash[n.lane].max(0.6);
            }
            if clock >= end {
                n.done = true;
                n.holding = false;
                // 頭の判定ぶんの遅れで数え漏れる分を少しだけ許す
                let ratio = ((n.got + 0.06) / n.dur).min(1.0);
                finished.push((n.lane, ratio));
            }
        }
        for (lane, ratio) in finished {
            self.judge_tail(lane, ratio);
        }

        // ミス判定 (頭を見逃したロングは 頭+尻 の 2 つぶん)
        let clock = self.clock;
        let mut missed = 0;
        for n in self.notes.iter_mut() {
            if !n.done && !n.holding && clock - n.t > Self::late_window(n) {
                n.done = true;
                missed += if n.dur > 0.0 { 2 } else { 1 };
            }
        }
        if missed > 0 {
            self.combo = 0;
            self.judged += missed;
            self.n_miss += missed;
            self.judge = ("MISS", 0xff5d73);
            self.judge_t = 1.0;
            self.hp = (self.hp - 0.05 * missed as f32).max(0.0);
            self.shake = 0.6;
        }
    }

    /// 自動テスト (KC_HOLD_TEST=1): ロングノーツの判定が仕様どおりか、仮想の時間で確かめる
    pub fn hold_selftest(songs: &[Song]) -> Vec<String> {
        let mut log = Vec::new();
        // シナリオ: (名前, 頭を押す時刻, キーを押している区間のリスト, 期待する判定)
        // ロングは 2.0 〜 4.0 秒 (2 秒)
        let cases: [(&str, f32, Vec<(f32, f32)>, &str); 7] = [
            ("全部押す", 2.0, vec![(2.0, 4.1)], "PERFECT"),
            ("9割押す (最後の0.2秒だけ離す)", 2.0, vec![(2.0, 3.8)], "PERFECT"),
            ("8割 (途中で0.4秒離して戻す)", 2.0, vec![(2.0, 2.8), (3.2, 4.0)], "GREAT"),
            ("半分で離して終わりまで放す", 2.0, vec![(2.0, 3.0)], "GOOD"),
            ("頭だけ押してすぐ離す", 2.0, vec![(2.0, 2.2)], "MISS"),
            ("頭を 0.3 秒遅れて押す (甘い窓)", 2.3, vec![(2.3, 4.1)], "GREAT"),
            ("頭を押さない", f32::NAN, vec![], "MISS"),
        ];
        for (name, press_at, holds, expect) in cases {
            let mut p = Play::for_editor(0, 0, songs);
            p.notes = vec![Note { t: 2.0, dur: 2.0, lane: 1, done: false, holding: false, got: 0.0 }];
            p.units = 2.0;
            let dt = 1.0 / 120.0;
            let mut clock = 1.5f32;
            let mut visible_until_end = true;
            let mut pressed = false;
            while clock < 5.0 {
                p.clock = clock;
                let down = holds.iter().any(|(a, b)| clock >= *a && clock < *b);
                p.held[1] = down;
                if !pressed && press_at.is_finite() && clock >= press_at {
                    p.hit(1);
                    pressed = true;
                }
                p.update_notes(dt);
                // 途中で離しても、終わりまでは note が残る (done にならない)
                if clock > 2.5 && clock < 3.95 && p.notes[0].done && press_at.is_finite() {
                    visible_until_end = false;
                }
                clock += dt;
            }
            log.push(format!(
                "{:<34} -> tail {:<8} (expect {:<8}) combo {} , note stayed until end: {}",
                name,
                p.judge.0,
                expect,
                p.combo,
                if press_at.is_finite() { visible_until_end.to_string() } else { "-".into() }
            ));
        }
        log
    }
}

impl Play {
    /// コンボ数字を、レーンの床に貼るためのテクスチャに描く (数が変わったときだけ)
    fn update_combo_tex(&mut self) {
        if self.combo < 2 || (self.combo_drawn == self.combo && self.combo_rt.is_some()) {
            return;
        }
        let rt = self
            .combo_rt
            .get_or_insert_with(|| {
                let r = render_target(512, 256);
                r.texture.set_filter(FilterMode::Linear);
                r
            })
            .clone();
        let mut cam = Camera2D::from_display_rect(Rect::new(0.0, 0.0, 512.0, 256.0));
        cam.render_target = Some(rt);
        set_camera(&cam);
        clear_background(Color::new(0.0, 0.0, 0.0, 0.0));
        let n = self.combo.to_string();
        let size = if n.len() >= 4 { 128.0 } else { 160.0 };
        glow_text_c(&n, 256.0, 160.0, size, WHITE, 1.0);
        text_c("COMBO", 256.0, 232.0, 44.0, hex(CYAN, 1.0));
        set_default_camera();
        self.combo_drawn = self.combo;
    }

    /// レーンの床に貼ったコンボ数字を描く (カメラの傾きと一緒に傾く)
    fn draw_combo_floor(&self) {
        let (Some(rt), true) = (&self.combo_rt, self.combo >= 2) else { return };
        let pop = 1.0 + 0.10 * self.combo_pop;
        let hw = 1.9 * pop;
        let (z0, z1) = (COMBO_Z0, COMBO_Z0 + COMBO_DEPTH * pop);
        // 描画先テクスチャは上下が反転している (v を逆に使う)。文字の左 (u=0) は +x 側 (画面の左) に置く。
        // 文字の上端は奥 (z1) 側
        quad3_tex(
            [vec3(hw, 0.016, z0), vec3(-hw, 0.016, z0), vec3(-hw, 0.016, z1), vec3(hw, 0.016, z1)],
            [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
            &rt.texture,
            Color::new(1.0, 1.0, 1.0, 0.55),
        );
    }
}

impl Play {
    /// 曲が終わったときの成績 (リザルト画面へ渡す)
    fn result_data(&self) -> crate::result::ResultData {
        let acc = if self.judged == 0 { 0.0 } else { self.acc_sum / self.judged as f32 * 100.0 };
        crate::result::ResultData {
            song: self.song,
            diff: self.diff,
            score: self.score.round().clamp(0.0, 1_000_000.0) as u32,
            acc,
            max_combo: self.max_combo,
            perfect: self.n_perfect,
            great: self.n_great,
            good: self.n_good,
            miss: self.n_miss,
        }
    }
}

