//! ツールバーの音楽ボタン (osu! と同じ配置): 押すと「再生中の曲」パネルが開く。
//! ボタンやパネルの上でマウスホイールを回すと音量が変わる (右隣に縦の音量バー)。
use crate::data::Song;
use crate::gfx::*;
use crate::music::Music;
use macroquad::prelude::*;
use crate::gfx::vc_width;

fn button_rect(w: f32, u: f32) -> Rect {
    let (_, al) = toolbar_layout(w, u);
    Rect::new(al - vc_width(u) - 18.0 * u - 62.0 * u, 4.0 * u, 62.0 * u, 26.0 * u)
}

fn popup_rect(w: f32, u: f32) -> Rect {
    Rect::new(w - 372.0 * u, 34.0 * u, 372.0 * u, 100.0 * u)
}

fn mouse() -> Vec2 {
    let (x, y) = mouse_position();
    vec2(x, y)
}

/// ボタン・開いているパネルの上にカーソルがあるか (曲リストのホイールスクロールと取り合わないため)
pub fn wants_wheel(music: &Music) -> bool {
    let (w, u) = (screen_width(), screen_height() / 720.0);
    let m = mouse();
    button_rect(w, u).contains(m) || (music.ui_open && popup_rect(w, u).contains(m))
}

/// パネルの上のクリックを、背面の画面に渡さないため
pub fn blocks_mouse(music: &Music) -> bool {
    let (w, u) = (screen_width(), screen_height() / 720.0);
    let m = mouse();
    button_rect(w, u).contains(m) || (music.ui_open && popup_rect(w, u).contains(m))
}

/// 音符のアイコン
fn draw_note(cx: f32, cy: f32, s: f32, c: Color) {
    let r = s * 0.26;
    draw_circle(cx - s * 0.42, cy + s * 0.34, r, c);
    draw_circle(cx + s * 0.38, cy + s * 0.2, r, c);
    draw_line(cx - s * 0.42 + r - 1.0, cy + s * 0.34, cx - s * 0.42 + r - 1.0, cy - s * 0.5, 2.0, c);
    draw_line(cx + s * 0.38 + r - 1.0, cy + s * 0.2, cx + s * 0.38 + r - 1.0, cy - s * 0.64, 2.0, c);
    draw_line(cx - s * 0.42 + r - 1.0, cy - s * 0.5, cx + s * 0.38 + r - 1.0, cy - s * 0.64, 3.0, c);
}

fn set_volume(v: i32) {
    crate::settings::set(|s| s.volume = v.clamp(0, 100) as u32);
}

pub fn bar(music: &mut Music, songs: &[Song]) {
    let (w, u) = (screen_width(), screen_height() / 720.0);
    let m = mouse();
    let dt = get_frame_time();
    music.vol_show = (music.vol_show - dt).max(0.0);
    let br = button_rect(w, u);
    let pr = popup_rect(w, u);

    // ---- 入力: ホイールで音量 / ボタンでパネルの開閉 / 外をクリックで閉じる
    let wheel = mouse_wheel().1;
    if wheel != 0.0 && (br.contains(m) || (music.ui_open && pr.contains(m))) {
        let v = crate::settings::get().volume as i32 + if wheel > 0.0 { 5 } else { -5 };
        set_volume(v);
        music.vol_show = 1.2;
    }
    if is_mouse_button_pressed(MouseButton::Left) {
        if br.contains(m) {
            music.ui_open = !music.ui_open;
        } else if music.ui_open && !pr.contains(m) {
            music.ui_open = false;
        }
    }

    // ---- 音楽ボタン (開いているときは赤ピンクの塗り) と、右隣の縦の音量バー
    let hover = br.contains(m);
    if music.ui_open {
        rrect(br.x, br.y, br.w, br.h, 8.0 * u, hex(0xe0306a, 1.0));
    } else if hover {
        rrect(br.x, br.y, br.w, br.h, 8.0 * u, hex(0xffffff, 0.12));
    }
    draw_note(br.x + 20.0 * u, br.y + br.h * 0.52, 15.0 * u, hex(0xffffff, if music.is_playing() || music.ui_open { 1.0 } else { 0.75 }));
    let vol = crate::settings::get().volume as f32 / 100.0;
    let (vx, vy, vh) = (br.x + br.w - 14.0 * u, br.y + 4.0 * u, br.h - 8.0 * u);
    rrect(vx, vy, 4.0 * u, vh, 2.0 * u, hex(0xffffff, 0.28));
    rrect(vx, vy + vh * (1.0 - vol), 4.0 * u, (vh * vol).max(2.0 * u), 2.0 * u, hex(0xffffff, 0.95));
    // 音量を変えた直後は、数値も出す
    if music.vol_show > 0.0 {
        let a = music.vol_show.min(1.0);
        let t = format!("音量 {}%", crate::settings::get().volume);
        let tw = text_w(&t, 15.0 * u) + 24.0 * u;
        rrect(br.x + br.w * 0.5 - tw * 0.5, 38.0 * u, tw, 28.0 * u, 14.0 * u, hex(0x1b1322, 0.95 * a));
        text_c(&t, br.x + br.w * 0.5, 57.0 * u, 15.0 * u, hex(0xffffff, a));
    }

    if !music.ui_open {
        return;
    }

    // ---- 再生中の曲パネル (osu! 風: 細長く、上に曲の絵、中央に曲名、操作ボタンは一列、いちばん下に進行バー)
    let song = music.target().and_then(|i| songs.get(i));
    let cur = music.target();
    draw_rectangle(pr.x - 1.0, pr.y, pr.w + 2.0, pr.h + 3.0, hex(0x000000, 0.35));
    draw_rectangle(pr.x, pr.y, pr.w, pr.h, hex(0x15101c, 0.98));
    match song.and_then(|s| s.cover.as_ref()) {
        Some(tex) => draw_cover(tex, pr.x, pr.y, pr.w, pr.h, Color::new(0.4, 0.4, 0.4, 1.0)),
        None => grad_rect_h(pr.x, pr.y, pr.w, pr.h, hex(0x3a1a4a, 1.0), hex(0x1c2a4a, 1.0)),
    }
    grad_rect(pr.x, pr.y, pr.w, pr.h, hex(0x0a0510, 0.25), hex(0x0a0510, 0.7));
    let cxm = pr.x + pr.w * 0.5;
    let tmax = pr.w - 40.0 * u;
    match song {
        Some(s) => {
            text_fit_c(&s.title, cxm + 1.0 * u, pr.y + 30.0 * u + 1.0 * u, 17.0 * u, tmax, hex(0x000000, 0.6));
            text_fit_c(&s.title, cxm, pr.y + 30.0 * u, 17.0 * u, tmax, WHITE);
            text_fit_c(&s.artist, cxm, pr.y + 47.0 * u, 11.0 * u, tmax, hex(0xffffff, 0.85));
        }
        None => text_c("停止中", cxm, pr.y + 36.0 * u, 15.0 * u, hex(0xffffff, 0.7)),
    }

    // ---- 進行バー (いちばん下。クリックで好きな位置へ)
    let (bx, bw) = (pr.x, pr.w);
    let by = pr.y + pr.h - 4.0 * u;
    let total = song.map(|s| s.end.unwrap_or(s.len_s as f32).max(1.0)).unwrap_or(1.0);
    let pos = music.pos().unwrap_or(0.0).min(total);
    draw_rectangle(bx, by, bw, 4.0 * u, hex(0xffffff, 0.18));
    draw_rectangle(bx, by, bw * pos / total, 4.0 * u, hex(0xffb020, 1.0));
    let seek_r = Rect::new(bx, by - 6.0 * u, bw, 12.0 * u);
    if is_mouse_button_pressed(MouseButton::Left) && seek_r.contains(m) {
        if let (Some(i), Some(_)) = (cur, music.current()) {
            music.play_from(songs, i, ((m.x - bx) / bw).clamp(0.0, 1.0) * total);
        }
    }

    // ---- ボタン一列: 左にランダム / 中央に 前へ・再生・次へ / 右にリスト (次の曲)
    let my0 = pr.y + 78.0 * u;
    let r = 6.0 * u;
    let hotc = |rc: Rect| if rc.contains(m) { hex(0xffb020, 1.0) } else { hex(0xffffff, 0.95) };
    let rp = Rect::new(cxm - 90.0 * u, my0 - 14.0 * u, 40.0 * u, 28.0 * u);
    let rt = Rect::new(cxm - 20.0 * u, my0 - 16.0 * u, 40.0 * u, 32.0 * u);
    let rn = Rect::new(cxm + 50.0 * u, my0 - 14.0 * u, 40.0 * u, 28.0 * u);
    let c = hotc(rp);
    let px0 = rp.x + rp.w * 0.5;
    draw_rectangle(px0 - r - 1.0 * u, my0 - r, 2.0 * u, r * 2.0, c);
    draw_triangle(vec2(px0 + r, my0 - r), vec2(px0 + r, my0 + r), vec2(px0 - r + 3.0 * u, my0), c);
    let c = hotc(rt);
    draw_circle_lines(cxm, my0, 13.0 * u, 2.0, c);
    if music.is_playing() {
        draw_rectangle(cxm - 4.5 * u, my0 - 5.5 * u, 3.0 * u, 11.0 * u, c);
        draw_rectangle(cxm + 1.5 * u, my0 - 5.5 * u, 3.0 * u, 11.0 * u, c);
    } else {
        draw_triangle(vec2(cxm - 3.0 * u, my0 - 6.5 * u), vec2(cxm - 3.0 * u, my0 + 6.5 * u), vec2(cxm + 6.5 * u, my0), c);
    }
    let c = hotc(rn);
    let nx0 = rn.x + rn.w * 0.5;
    draw_triangle(vec2(nx0 - r, my0 - r), vec2(nx0 - r, my0 + r), vec2(nx0 + r - 3.0 * u, my0), c);
    draw_rectangle(nx0 + r - 1.0 * u, my0 - r, 2.0 * u, r * 2.0, c);
    if is_mouse_button_pressed(MouseButton::Left) {
        if rp.contains(m) {
            music.skip(songs, -1);
        } else if rt.contains(m) {
            if music.target().is_none() {
                music.play(songs, crate::music::random_audio_song(songs).unwrap_or(0));
            } else {
                music.toggle_pause();
            }
        } else if rn.contains(m) {
            music.skip(songs, 1);
        }
    }
}

/// 毎フレーム、シーンを動かす前に呼ぶ: パネルの上にカーソルがあれば、下の画面のマウス入力を止める
pub fn update_block(music: &Music) {
    set_mouse_block(blocks_mouse(music));
}
