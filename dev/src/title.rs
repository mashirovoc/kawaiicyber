use crate::gfx::*;
use crate::Go;
use macroquad::prelude::*;

pub struct Title {
    open: f32,
    is_open: bool,
    sel: usize,
    sel_y: f32,
    intro: f32,
    shake: f32,
    last_sel: usize,
    last_open: bool,
}

const ITEMS: [(&str, &str); 4] = [("あそぶ", "PLAY"), ("譜面作成", "EDIT"), ("せってい", "OPTIONS"), ("おわる", "EXIT")];

impl Title {
    pub fn new() -> Self {
        Title { open: 0.0, is_open: std::env::var("KC_OPEN").is_ok(), sel: 0, sel_y: 0.0, intro: 0.0, shake: 0.0, last_sel: 0, last_open: false }
    }

    fn activate(&mut self, i: usize, cur: usize) -> Option<Go> {
        crate::sfx::play(["menu-play-click", "menu-freeplay-click", "menu-options-click", "back-button-click"][i.min(3)]);
        match i {
            0 => Some(Go::Select(cur)),
            1 => Some(Go::SelectEdit(cur)),
            2 => Some(Go::Settings(None)),
            _ => Some(Go::Quit),
        }
    }

    pub fn frame(&mut self, dt: f32, t: f64, songs: &[crate::data::Song], music: &mut crate::music::Music) -> Option<Go> {
        let (w, h) = (screen_width(), screen_height());
        let u = h / 720.0;
        let ts = t as f32;
        let bpm = 128.0;
        // 流れている曲 (プレイを途中で抜けた曲など) をそのまま引き継ぐ。何も流れていなければ最初の曲
        let cur = music.target().unwrap_or(0).min(songs.len().saturating_sub(1));
        music.play(songs, cur);
        let (beat, bidx) = match (music.pos(), music.current()) {
            (Some(p), Some(c)) => crate::music::beat_info(&songs[c], p, t),
            _ => (pulse(t, bpm), (t * bpm / 60.0) as i32),
        };
        let mut go = None;

        self.intro = damp(self.intro, 1.0, 2.6, dt);
        self.open = damp(self.open, if self.is_open { 1.0 } else { 0.0 }, 8.0, dt);
        self.sel_y = damp(self.sel_y, self.sel as f32, 16.0, dt);
        self.shake = damp(self.shake, 0.0, 10.0, dt);
        let intro = smooth(self.intro);

        // レイアウト
        let wx = w * 0.07 - (1.0 - intro) * 300.0 * u; // ワードマーク左端
        let wy = h * 0.29;
        let menu_y = h * 0.50;

        // ---- input
        let (mx, my) = crate::gfx::ui::mouse_position();
        let mouse = vec2(mx, my);
        let mark = Rect::new(wx, wy - 120.0 * u, 560.0 * u, 200.0 * u);
        if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) && mark.contains(mouse) && !self.is_open {
            self.is_open = true;
        }
        if crate::gfx::keys::is_key_pressed(KeyCode::Space) || crate::gfx::keys::is_key_pressed(KeyCode::Enter) {
            if !self.is_open {
                self.is_open = true;
            } else {
                go = self.activate(self.sel, cur);
            }
        }
        if crate::gfx::keys::is_key_pressed(KeyCode::Escape) {
            if self.is_open {
                self.is_open = false;
            } else {
                go = Some(Go::Quit);
            }
        }
        if self.is_open {
            if crate::gfx::keys::is_key_pressed(KeyCode::Up) || crate::gfx::keys::is_key_pressed(KeyCode::F) {
                self.sel = (self.sel + ITEMS.len() - 1) % ITEMS.len();
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Down) || crate::gfx::keys::is_key_pressed(KeyCode::J) {
                self.sel = (self.sel + 1) % ITEMS.len();
            }
        }

        // 効果音: メニューを開いた / 選択が動いた
        if self.is_open != self.last_open {
            self.last_open = self.is_open;
            crate::sfx::play(if self.is_open { "select-expand" } else { "click-close" });
        } else if self.sel != self.last_sel {
            crate::sfx::play(["menu-play-hover", "menu-freeplay-hover", "menu-options-hover", "menu-exit-hover"][self.sel.min(3)]);
        }
        self.last_sel = self.sel;

        // ---- draw
        background(t, beat, hex(NPINK, 1.0));

        // ポップちゃん (右側)
        let ch = h * 0.94;
        let cx = w * 0.78 + (1.0 - intro) * 300.0 * u;
        let (hop, sc, tilt) = crate::music::bounce(beat, bidx);
        let cy = h * 0.52 + (ts * 1.6).sin() * 4.0 * u - hop * 18.0 * u;
        for k in 0..14 {
            let f = k as f32 / 14.0;
            draw_circle(cx, h * 0.5, ch * 0.5 * (1.0 - f), hex(NPINK, 0.018 + 0.006 * beat));
        }
        draw_img(TEX_TACHIE, cx, cy, ch * sc, tilt, hex(0xffffff, intro));

        // ワードマーク
        let a = intro;
        let g = ((t * 0.9).fract() < 0.05) as i32 as f32;
        let jit = g * (hash((t * 60.0) as u32) - 0.5) * 12.0 * u;
        let big = 128.0 * u;
        // 影 (ピンク)
        text_l("kawaii", wx + 5.0 * u, wy + 5.0 * u, big, hex(NPINK, 0.35 * a));
        if g > 0.0 {
            text_l("kawaii", wx + jit + 4.0, wy, big, hex(CYAN, 0.85));
            text_l("kawaii", wx - jit - 4.0, wy, big, hex(NPINK, 0.8));
        }
        text_l("kawaii", wx, wy, big, hex(0xffffff, a));
        let cy2 = wy + 78.0 * u;
        text_l("//", wx, cy2, 78.0 * u, hex(NPINK, a));
        let sw = text_w("//", 78.0 * u);
        text_l("cyber", wx + sw, cy2, 78.0 * u, hex(CYAN, a));
        // ビートで走るライン
        let lw = 430.0 * u;
        rrect(wx, cy2 + 22.0 * u, lw, 4.0 * u, 2.0 * u, hex(0xffffff, 0.12 * a));
        let p = ((t * bpm / 60.0 * 0.25) as f32).fract();
        rrect_h(wx + (lw - 120.0 * u) * p, cy2 + 22.0 * u, 120.0 * u, 4.0 * u, 2.0 * u, hex(NPINK, 0.0), hex(CYAN, a));

        // メニュー (ピル)
        let bw = 300.0 * u;
        let bh = 46.0 * u;
        for (i, (jp, en)) in ITEMS.iter().enumerate() {
            let ap = ((self.open * 1.5 - i as f32 * 0.2).clamp(0.0, 1.0)).powi(2);
            if ap < 0.01 {
                continue;
            }
            let d = i as f32 - self.sel_y;
            let selw = (1.0 - d.abs()).max(0.0);
            let x = wx + (1.0 - ap) * -80.0 * u + selw * 14.0 * u;
            let y = menu_y + i as f32 * (bh + 12.0 * u);
            let shake = 0.0;

            let rect = Rect::new(x, y, bw, bh);
            if self.is_open && rect.contains(mouse) {
                if crate::gfx::ui::mouse_delta_position().length() > 0.0 {
                    self.sel = i;
                }
                if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
                    go = self.activate(i, cur);
                }
            }

            let fill_l = mix(hex(0x1b1322, 0.9), hex(NPINK, 1.0), selw);
            let fill_r = mix(hex(0x1b1322, 0.6), hex(NVIOLET, 1.0), selw);
            // 斜めの板 (曲選択と同じデザイン)。選択中はピンク→紫、左に色の帯
            let sk = 12.0 * u;
            slant_grad(x + shake, y, bw, bh, sk, with_a(fill_l, ap * fill_l.a), with_a(fill_r, ap * fill_r.a));
            slant_outline(x + shake, y, bw, bh, sk, 1.0 + selw, hex(0xffffff, (0.14 + 0.7 * selw) * ap));
            let tc = mix(hex(0xffffff, 1.0), hex(0x2a1330, 1.0), selw);
            let (ix, iy) = (x + shake + 38.0 * u, y + bh * 0.5);
            let ic = with_a(tc, ap);
            match i {
                0 => icon_play(ix, iy, 8.0 * u, ic),
                1 => icon_plus(ix, iy, 8.0 * u, ic),
                2 => icon_gear(ix, iy, 8.0 * u, ic),
                _ => icon_back(ix, iy, 8.0 * u, ic),
            }
            text_l(jp, x + shake + 62.0 * u, y + bh * 0.5 + 6.0 * u, 18.0 * u, with_a(tc, ap));
            text_r(en, x + shake + bw - 26.0 * u, y + bh * 0.5 + 4.0 * u, 11.0 * u, with_a(tc, 0.6 * ap));
        }

        toolbar(t, "kawaii//cyber");
        crate::miniplayer::bar(music, songs);
        if !self.is_open {
            let al = 0.45 + 0.55 * (ts * 3.0).sin().abs();
            text_l("[ SPACE ]  でスタート", wx + 4.0 * u, menu_y + 30.0 * u, 16.0 * u, hex(0xffffff, al * intro * (1.0 - self.open)));
        }
        text_l("v0.1  UI prototype", 20.0 * u, h - 14.0 * u, 11.0 * u, hex(0xffffff, 0.4));

        go
    }
}
