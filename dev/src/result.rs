//! 曲が終わったあとのリザルト画面: ランク・スコア・判定の内訳・ベスト更新。ポップちゃんが祝ってくれる

use crate::data::*;
use crate::gfx::*;
use crate::Go;
use macroquad::prelude::*;

/// プレイ終了時の成績
#[derive(Clone)]
pub struct ResultData {
    pub song: usize,
    pub diff: usize,
    pub score: u32,
    pub acc: f32,
    pub max_combo: u32,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
}

pub struct ResultScreen {
    d: ResultData,
    best_before: u32,
    new_best: bool,
    /// 開いてからの秒数 (演出の進行)
    t: f32,
    rank_sounded: bool,
    hits: Option<crate::hitsound::HitSounds>,
    sel: usize,
}

const COUNT_UP: f32 = 1.6; // スコアが数え上がる時間
const RANK_AT: f32 = 1.9; // ランクが出る時刻

impl ResultScreen {
    /// Discord のアクティビティ用: (曲, 得点)
    pub fn info(&self) -> (usize, u32) {
        (self.d.song, self.d.score)
    }

    pub fn new(d: ResultData, best_before: u32, new_best: bool) -> Self {
        ResultScreen { d, best_before, new_best, t: 0.0, rank_sounded: false, hits: None, sel: 0 }
    }

    pub fn frame(&mut self, dt: f32, t: f64, songs: &[Song]) -> Option<Go> {
        let (w, h) = (screen_width(), screen_height());
        let u = h / 720.0;
        let s = &songs[self.d.song];
        let dif = &s.diffs[self.d.diff.min(s.diffs.len() - 1)];
        let mut go = None;
        self.t += dt;
        let rank = rank_of(self.d.score);
        let rcol = match rank {
            "SSS" | "SS" | "S" => NYELLOW,
            "AAA" | "AA" | "A" => NPINK,
            "B" => CYAN,
            _ => NVIOLET,
        };

        // ---- 入力
        if crate::gfx::keys::is_key_pressed(KeyCode::Left) || crate::gfx::keys::is_key_pressed(KeyCode::Right) || crate::gfx::keys::is_key_pressed(KeyCode::S) || crate::gfx::keys::is_key_pressed(KeyCode::L) {
            self.sel = 1 - self.sel;
        }
        if crate::gfx::keys::is_key_pressed(KeyCode::R) {
            go = Some(Go::Play(self.d.song, self.d.diff));
        }
        if crate::gfx::keys::is_key_pressed(KeyCode::Escape) {
            go = Some(Go::Select(self.d.song));
        }
        if crate::gfx::keys::is_key_pressed(KeyCode::Enter) || crate::gfx::keys::is_key_pressed(KeyCode::Space) {
            go = Some(if self.sel == 0 { Go::Select(self.d.song) } else { Go::Play(self.d.song, self.d.diff) });
        }
        // 演出を飛ばす: 数え上げの途中でキーを押すと一気に最後まで (決定キーは遷移なので、別キーで)
        if crate::gfx::keys::is_key_pressed(KeyCode::Tab) && self.t < RANK_AT + 0.6 {
            self.t = RANK_AT + 0.6;
        }

        // ---- 描画
        background(t, 0.0, hex(s.color, 1.0));
        if let Some(tex) = crate::data::cover_full(s) {
            draw_cover(&tex, 0.0, 0.0, w, h, Color::new(0.5, 0.5, 0.55, 0.30));
        }
        grad_rect_h(0.0, 0.0, w, h, hex(0x0c0710, 0.60), hex(0x0c0710, 0.10));
        let intro = smooth(self.t / 0.5);

        // 右: ポップちゃん (ランクが出たら跳ねて喜ぶ)
        let rank_t = (self.t - RANK_AT).max(0.0);
        let cheer = if self.t >= RANK_AT { (-rank_t * 3.0).exp() } else { 0.0 };
        let cx = w * 0.82 + (1.0 - intro) * 300.0 * u;
        let cy = h * 0.54 + (t as f32 * 1.8).sin() * 5.0 * u - cheer * 40.0 * u;
        for k in 0..14 {
            let f = k as f32 / 14.0;
            draw_circle(cx, h * 0.5, h * 0.46 * (1.0 - f), hex(rcol, 0.018 + 0.01 * cheer));
        }
        draw_img(TEX_TACHIE, cx, cy, h * 0.92 * (1.0 + 0.03 * cheer), (t as f32 * 1.1).sin() * 0.02 + cheer * 0.05, hex(0xffffff, intro));

        // 見出し: 曲名・難易度
        let lx = 60.0 * u;
        text_l("RESULT", lx, 62.0 * u, 20.0 * u, hex(NPINK, intro));
        text_fit_l(&s.title, lx, 112.0 * u, 44.0 * u, w * 0.5 - lx, hex(0xffffff, intro));
        text_fit_l(&s.artist, lx, 144.0 * u, 22.0 * u, w * 0.5 - lx, hex(0xffffff, 0.75 * intro));
        let dc = hex(dif.color, 1.0);
        rrect(lx, 162.0 * u, 88.0 * u, 28.0 * u, 14.0 * u, with_a(dc, intro));
        star(lx + 18.0 * u, 176.0 * u, 8.0 * u, hex(0x2a1330, intro));
        text_l(&dif.level.to_string(), lx + 34.0 * u, 183.0 * u, 20.0 * u, hex(0x2a1330, intro));
        text_l(dif.name, lx + 100.0 * u, 183.0 * u, 20.0 * u, hex(0xffffff, 0.85 * intro));

        // スコア (数え上げ)
        let k = smooth(self.t / COUNT_UP);
        let shown = (self.d.score as f32 * k).round() as u32;
        text_l("SCORE", lx, 246.0 * u, 18.0 * u, hex(0xffffff, 0.6 * intro));
        text_l(&format!("{:07}", shown), lx, 330.0 * u, 84.0 * u, hex(0xffffff, intro));
        // ベスト
        if self.t > COUNT_UP {
            let a = smooth((self.t - COUNT_UP) / 0.4);
            if self.new_best {
                let pulse = 0.85 + 0.15 * (t as f32 * 6.0).sin();
                rrect(lx, 348.0 * u, 230.0 * u, 34.0 * u, 17.0 * u, with_a(mix(hex(NYELLOW, 1.0), hex(NPINK, 1.0), 0.3), a * pulse));
                text_c("NEW RECORD!", lx + 115.0 * u, 372.0 * u, 20.0 * u, hex(0x2a1330, a));
                if self.best_before > 0 {
                    text_l(&format!("前回 {:07}  (+{})", self.best_before, self.d.score - self.best_before), lx + 246.0 * u, 372.0 * u, 18.0 * u, hex(0xffffff, 0.7 * a));
                }
            } else {
                text_l(&format!("BEST {:07}", self.best_before.max(self.d.score)), lx, 372.0 * u, 20.0 * u, hex(0xffffff, 0.7 * a));
            }
        }

        // 判定の内訳 (順番にスライドイン)
        let rows = [("PERFECT", self.d.perfect, CYAN), ("GREAT", self.d.great, NPINK), ("GOOD", self.d.good, NYELLOW), ("MISS", self.d.miss, 0xff5d73u32)];
        let total = (self.d.perfect + self.d.great + self.d.good + self.d.miss).max(1) as f32;
        for (i, (name, n, col)) in rows.iter().enumerate() {
            let a = smooth((self.t - 0.4 - i as f32 * 0.18) / 0.4);
            let y = 430.0 * u + i as f32 * 40.0 * u;
            let x = lx - (1.0 - a) * 80.0 * u;
            rrect(x, y, 380.0 * u, 32.0 * u, 16.0 * u, hex(0x0a0510, 0.75 * a));
            rrect_h(x, y, (380.0 * u * (*n as f32 / total) * a).max(32.0 * u), 32.0 * u, 16.0 * u, with_a(hex(*col, 1.0), 0.35 * a), with_a(hex(*col, 1.0), 0.05 * a));
            text_l(name, x + 16.0 * u, y + 23.0 * u, 18.0 * u, hex(*col, a));
            text_r(&n.to_string(), x + 364.0 * u, y + 23.0 * u, 22.0 * u, hex(0xffffff, a));
        }
        let a2 = smooth((self.t - 1.2) / 0.4);
        text_l("ACCURACY", lx + 420.0 * u, 456.0 * u, 16.0 * u, hex(0xffffff, 0.6 * a2));
        text_l(&format!("{:.2}%", self.d.acc), lx + 420.0 * u, 492.0 * u, 36.0 * u, hex(CYAN, a2));
        text_l("MAX COMBO", lx + 420.0 * u, 536.0 * u, 16.0 * u, hex(0xffffff, 0.6 * a2));
        text_l(&self.d.max_combo.to_string(), lx + 420.0 * u, 572.0 * u, 36.0 * u, hex(NPINK, a2));

        // ランク (どーんと出る)
        if self.t >= RANK_AT {
            if !self.rank_sounded {
                self.rank_sounded = true;
                let hs = self.hits.get_or_insert_with(crate::hitsound::HitSounds::new);
                hs.play(5, 1.0);
                if self.d.score >= 700_000 {
                    crate::sfx::play_v("applause", 0.9);
                }
            }
            let p = (rank_t / 0.5).min(1.0);
            let sc = ease_out_back(p).max(0.0);
            let rx = w * 0.56;
            let ry = h * 0.40;
            let size = 220.0 * u * sc;
            glow_text_c(rank, rx, ry + size * 0.35, size, hex(rcol, 1.0), 2.0 + cheer * 2.0);
            text_c("RANK", rx, ry - 140.0 * u, 18.0 * u, hex(0xffffff, 0.6 * p));
            // きらきら
            for i in 0..10u32 {
                let ang = hash(i) * std::f32::consts::TAU + t as f32 * 0.5;
                let r = (150.0 + 90.0 * hash(i + 50)) * u * p;
                let tw = ((t as f32 * 3.0 + i as f32).sin() * 0.5 + 0.5) * (1.0 - rank_t.min(3.0) / 4.0);
                draw_circle(rx + ang.cos() * r * 1.5, ry + ang.sin() * r * 0.9, (2.0 + 3.0 * hash(i + 9)) * u, hex(0xffffff, tw * 0.8));
            }
        }

        // ボタン (曲選択と同じ、斜めの板 + アイコン)
        let by = h - 80.0 * u;
        let items = [("曲選択へ", "SPACE", Go::Select(self.d.song)), ("もう一度", "R", Go::Play(self.d.song, self.d.diff))];
        let (mx, my) = crate::gfx::ui::mouse_position();
        for (i, (label, key, target)) in items.into_iter().enumerate() {
            let bw = 230.0 * u;
            let bh = 44.0 * u;
            let x = lx + i as f32 * (bw + 14.0 * u);
            let r = Rect::new(x, by, bw, bh);
            let hover = r.contains(vec2(mx, my));
            if hover && crate::gfx::ui::mouse_delta_position().length() > 0.0 {
                self.sel = i;
            }
            let on = self.sel == i;
            if on {
                slant_grad(x, by, bw, bh, 12.0 * u, hex(NPINK, 1.0), hex(NVIOLET, 1.0));
            } else {
                slant(x, by, bw, bh, 12.0 * u, hex(0x1b1322, 0.9));
            }
            slant_outline(x, by, bw, bh, 12.0 * u, 1.0 + on as i32 as f32, hex(0xffffff, if on { 0.9 } else { 0.25 }));
            let tc = if on { hex(0x2a1330, 1.0) } else { WHITE };
            if i == 0 {
                icon_back(x + 36.0 * u, by + bh * 0.5, 7.0 * u, tc);
            } else {
                icon_shuffle(x + 36.0 * u, by + bh * 0.5, 7.0 * u, tc);
            }
            text_l(label, x + 60.0 * u, by + bh * 0.5 + 5.0 * u, 15.0 * u, tc);
            let kw = text_w(key, 9.5 * u) + 12.0 * u;
            slant(x + bw - kw - 22.0 * u, by + 14.0 * u, kw, 16.0 * u, 4.0 * u, hex(0x2a1330, if on { 0.4 } else { 0.7 }));
            text_c(key, x + bw - kw * 0.5 - 22.0 * u + 2.0 * u, by + 26.0 * u, 9.5 * u, hex(0xffffff, 0.9));
            if hover && crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
                go = Some(target);
            }
        }
        if self.t < RANK_AT + 0.6 {
            text_r("Tab: 演出をスキップ", w - 30.0 * u, h - 24.0 * u, 14.0 * u, hex(0xffffff, 0.35));
        }
        go
    }
}
