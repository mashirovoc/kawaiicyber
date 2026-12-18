//! ゲーム内チャット・ボイスチャットの画面 (osu! のチャットオーバーレイと同じ作り)。
//! 画面の下いっぱいに出る平らなパネル。左にチャンネルとボイスの部屋の一覧、右にメッセージ (名前を右そろえの列に並べ、
//! 1 行おきに縞)、いちばん下に入力欄。通話中は入力欄の上に通話のバーが出る。F9 か、ツールバーの吹き出しで開閉する。
use crate::gfx::*;
use crate::social::{Phase, Social, CHANNELS, VC_ROOMS};
use macroquad::prelude::*;

pub struct Chat {
    pub open: bool,
    social: Social,
    /// 前のフレームのボイスの状態 (接続, ミュート, スピーカーミュート)。変わったら効果音を鳴らす
    prev_vc: (bool, bool, bool),
    input: String,
    bs_t: f32,
    /// メッセージの上スクロール量 (0 = いちばん新しい所)
    scroll: f32,
    /// 左の一覧のスクロール量
    side_scroll: f32,
    /// 選んでいるテキストチャンネル
    chan: usize,
    seen: usize,
    /// ひらくアニメーション 0..1
    anim: f32,
    dev_tried: bool,
    dev_said: bool,
    tex: std::collections::HashMap<u64, Texture2D>,
}

const NAME_COLORS: [u32; 8] = [NPINK, CYAN, NYELLOW, NMINT, 0xff9a5a, 0xb48cff, 0x6ecbff, 0xff7a90];

// osu! のチャットの配色 (紫がかった灰色のパネル)
const C_BODY: u32 = 0x2f2535;
const C_HEAD: u32 = 0x3d3042;
const C_SIDE: u32 = 0x19151c;
const C_INPUT: u32 = 0x231b28;

fn name_color(n: &str) -> Color {
    let h = n.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    hex(NAME_COLORS[(h as usize) % NAME_COLORS.len()], 1.0)
}

/// 幅に収まるように文字を折り返す
fn wrap(text: &str, size: f32, maxw: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        let mut t = cur.clone();
        t.push(ch);
        if text_w(&t, size) > maxw && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            cur.push(ch);
        } else {
            cur = t;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

pub fn mic_icon(cx: f32, cy: f32, s: f32, c: Color, off: bool) {
    rrect(cx - s * 0.32, cy - s * 0.75, s * 0.64, s * 1.1, s * 0.32, c);
    draw_circle_lines(cx, cy - s * 0.1, s * 0.62, 1.8, c);
    draw_line(cx, cy + s * 0.55, cx, cy + s * 0.9, 1.8, c);
    draw_line(cx - s * 0.35, cy + s * 0.9, cx + s * 0.35, cy + s * 0.9, 1.8, c);
    if off {
        draw_line(cx - s * 0.8, cy - s * 0.8, cx + s * 0.8, cy + s * 0.8, 2.4, hex(0xff5d73, 1.0));
    }
}

pub fn headphone_icon(cx: f32, cy: f32, s: f32, c: Color, off: bool) {
    draw_circle_lines(cx, cy, s * 0.7, 1.8, c);
    draw_rectangle(cx - s * 0.85, cy, s * 0.4, s * 0.7, c);
    draw_rectangle(cx + s * 0.45, cy, s * 0.4, s * 0.7, c);
    if off {
        draw_line(cx - s * 0.8, cy - s * 0.8, cx + s * 0.8, cy + s * 0.8, 2.4, hex(0xff5d73, 1.0));
    }
}

/// スピーカー (ボイスの部屋)
fn speaker_icon(cx: f32, cy: f32, s: f32, c: Color) {
    draw_rectangle(cx - s * 0.7, cy - s * 0.3, s * 0.5, s * 0.6, c);
    draw_triangle(vec2(cx - s * 0.2, cy - s * 0.3), vec2(cx - s * 0.2, cy + s * 0.3), vec2(cx + s * 0.35, cy + s * 0.8), c);
    draw_triangle(vec2(cx - s * 0.2, cy - s * 0.3), vec2(cx + s * 0.35, cy - s * 0.8), vec2(cx + s * 0.35, cy + s * 0.8), c);
}

/// 左の一覧の 1 行
#[derive(Clone, Copy)]
enum Ent {
    Head(&'static str),
    Chan(usize),
    Room(usize),
    /// いまの部屋にいる人 (members の番号)
    Member(usize),
}

impl Chat {
    pub fn new(open: bool) -> Self {
        Chat { open, social: Social::new(), prev_vc: (false, false, false), input: String::new(), bs_t: 0.0, scroll: 0.0, side_scroll: 0.0, chan: 0, seen: 0, anim: 0.0, dev_tried: false, dev_said: false, tex: std::collections::HashMap::new() }
    }

    /// 開発用: KC_CHAT_LOGIN=1 で、起動したらすぐログインを始める。KC_CHAT_SAY / KC_CHAT_VC でメッセージ送信・通話参加
    pub fn dev_login(&mut self) {
        if self.social.lobby_ready() && !self.dev_said {
            self.dev_said = true;
            if let Ok(t) = std::env::var("KC_CHAT_SAY") {
                for part in t.split("||") {
                    self.social.send(0, part);
                }
            }
            if std::env::var("KC_CHAT_VC").is_ok() {
                self.social.join_voice(0);
            }
        }
        if self.social.phase == Phase::LoggedOut && !self.dev_tried {
            self.dev_tried = true;
            self.social.login();
        }
    }

    /// ユーザーのアイコンのテクスチャ (取得できていれば)
    fn avatar_tex(&mut self, id: u64) -> Option<Texture2D> {
        if let Some(t) = self.tex.get(&id) {
            return Some(t.clone());
        }
        let (w, h, rgba) = self.social.avatar(id)?.clone();
        let t = Texture2D::from_rgba8(w as u16, h as u16, &rgba);
        t.set_filter(FilterMode::Linear);
        self.tex.insert(id, t.clone());
        Some(t)
    }

    /// アイコンを丸く描く。なければ名前の頭文字の丸
    fn draw_avatar(&mut self, id: u64, name: &str, x: f32, y: f32, s: f32) {
        match self.avatar_tex(id) {
            Some(t) => rrect_tex(&t, x, y, s, s, s * 0.5, (0.0, 0.0, 1.0, 1.0), WHITE),
            None => {
                draw_circle(x + s * 0.5, y + s * 0.5, s * 0.5, with_a(name_color(name), 0.85));
                let ini: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                text_c(&ini, x + s * 0.5, y + s * 0.5 + s * 0.22, s * 0.58, hex(0x2a1330, 1.0));
            }
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// 未読のメッセージ数 (閉じている間のぶん)
    /// ツールバーのボイスボタン用: (接続中, マイクミュート, スピーカーミュート)
    /// ボイスの状態が変わったときの効果音 (接続・切断・ミュート・スピーカーミュート)
    pub fn vc_sfx(&mut self) {
        let now = self.vc_state();
        let p = self.prev_vc;
        if now.0 != p.0 {
            crate::sfx::play(if now.0 { "select-expand" } else { "menu-back-click" });
        } else if now.0 {
            if now.2 != p.2 {
                crate::sfx::play(if now.2 { "key-delete" } else { "key-confirm" });
            } else if now.1 != p.1 {
                crate::sfx::play(if now.1 { "check-off" } else { "check-on" });
            }
        }
        self.prev_vc = now;
    }

    pub fn vc_state(&self) -> (bool, bool, bool) {
        (self.social.in_call, self.social.muted, self.social.deafened)
    }

    /// ツールバーからの操作 (1: ミュート, 2: スピーカーミュート, 3: 退出)
    pub fn vc_request(&mut self, r: u8) {
        match r {
            1 => self.social.set_mute(!self.social.muted),
            2 => self.social.set_deaf(!self.social.deafened),
            3 => self.social.leave_voice(),
            _ => {}
        }
    }

    pub fn unread(&self) -> usize {
        if self.open { 0 } else { self.social.msgs.len().saturating_sub(self.seen) }
    }

    /// 毎フレーム: SDK を回して、開いていれば描いて操作する
    pub fn frame(&mut self, dt: f32, _t: f64) {
        self.frame_inner(dt);
    }

    fn frame_inner(&mut self, dt: f32) {
        self.social.update();
        self.anim = damp(self.anim, if self.open { 1.0 } else { 0.0 }, 14.0, dt);
        if self.open {
            self.seen = self.social.msgs.len();
        }
        if self.anim < 0.01 {
            return;
        }
        let (w, h) = (screen_width(), screen_height());
        let u = h / 720.0;
        let ia = smooth(self.anim);
        let ph = (h * 0.40).max(300.0 * u);
        let py = h - ph * ia;
        let m = vec2(mouse_position().0, mouse_position().1);
        let click = is_mouse_button_pressed(MouseButton::Left);
        let hh = 38.0 * u;

        // ---- パネル: 本体 + 見出し
        draw_rectangle(0.0, py, w, ph + 2.0, hex(C_BODY, 1.0));
        let by = py + hh;
        let bh = ph - hh;
        match self.social.phase.clone() {
            Phase::Unavailable(why) => {
                text_c("チャットを使えません", w * 0.5, by + bh * 0.42, 16.0 * u, WHITE);
                text_c(&fit_text(&why, 11.0 * u, w - 80.0 * u), w * 0.5, by + bh * 0.42 + 26.0 * u, 11.0 * u, hex(0xffffff, 0.55));
            }
            Phase::LoggedOut | Phase::LoggingIn => {
                let cx = w * 0.5;
                let cy = by + bh * 0.34;
                icon_chat(cx, cy - 30.0 * u, 20.0 * u, hex(NPINK, 1.0));
                text_c("Discord でログインして、みんなとチャット・ボイスチャット", cx, cy + 14.0 * u, 15.0 * u, WHITE);
                text_c("ブラウザ (または Discord アプリ) で許可の画面が開きます", cx, cy + 36.0 * u, 11.0 * u, hex(0xffffff, 0.55));
                let busy = self.social.phase == Phase::LoggingIn;
                let br = Rect::new(cx - 130.0 * u, cy + 56.0 * u, 260.0 * u, 38.0 * u);
                let hot = br.contains(m) && !busy;
                slant_grad(br.x, br.y, br.w, br.h, 10.0 * u, hex(if hot { 0xff8cba } else { NPINK }, if busy { 0.4 } else { 1.0 }), hex(NVIOLET, if busy { 0.4 } else { 1.0 }));
                text_c(if busy { "許可を待っています…" } else { "Discord でログイン" }, br.x + br.w * 0.5, br.y + 25.0 * u, 13.0 * u, hex(0x2a1330, 1.0));
                if click && hot {
                    self.social.login();
                }
                if !self.social.note.is_empty() {
                    text_c(&fit_text(&self.social.note, 11.0 * u, w - 80.0 * u), cx, br.y + br.h + 24.0 * u, 11.0 * u, hex(0xff8a9a, 1.0));
                }
            }
            Phase::Connecting => {
                text_c("接続しています…", w * 0.5, by + bh * 0.45, 14.0 * u, hex(0xffffff, 0.7));
            }
            Phase::Ready => self.draw_ready(w, by, bh, u, m, click, dt),
        }

        // 見出しは、リストより後に描く (スクロールした行が見出しの上にはみ出さないように)
        draw_rectangle(0.0, py, w, hh, hex(C_HEAD, 1.0));
        icon_chat(24.0 * u, py + hh * 0.5, 8.5 * u, WHITE);
        text_l("チャット", 46.0 * u, py + hh * 0.5 + 5.0 * u, 14.0 * u, WHITE);
        // 接続の状態
        let (sc, st) = match &self.social.phase {
            Phase::Ready => (hex(NMINT, 1.0), format!("接続中: {}", self.social.me.clone().unwrap_or_default())),
            Phase::Connecting => (hex(NYELLOW, 1.0), "接続しています…".to_string()),
            Phase::LoggingIn => (hex(NYELLOW, 1.0), "許可を待っています…".to_string()),
            Phase::LoggedOut => (hex(0xffffff, 0.5), "ログアウト中".to_string()),
            Phase::Unavailable(_) => (hex(0xff5d73, 1.0), "使えません".to_string()),
        };
        let sx = 46.0 * u + text_w("チャット", 14.0 * u) + 22.0 * u;
        draw_circle(sx, py + hh * 0.5, 3.5 * u, sc);
        text_l(&st, sx + 10.0 * u, py + hh * 0.5 + 4.0 * u, 11.0 * u, with_a(sc, 0.95));
        // 右: サーバーに参加 / ログアウト
        let rx = w - 16.0 * u;
        if matches!(self.social.phase, Phase::Ready) {
            let lb = Rect::new(rx - 96.0 * u, py + 7.0 * u, 96.0 * u, hh - 14.0 * u);
            draw_rectangle(lb.x, lb.y, lb.w, lb.h, if lb.contains(m) { hex(0xffffff, 0.18) } else { hex(0xffffff, 0.08) });
            text_c("ログアウト", lb.x + lb.w * 0.5, lb.y + lb.h * 0.5 + 4.0 * u, 10.5 * u, hex(0xffffff, 0.85));
            if click && lb.contains(m) {
                self.social.logout();
            }
        }
    }

    fn draw_ready(&mut self, w: f32, by: f32, bh: f32, u: f32, m: Vec2, click: bool, dt: f32) {
        let sw = 210.0 * u;
        let input_h = 40.0 * u;
        let bar_h = 0.0f32;

        // ================= 左: チャンネルとボイスの部屋 (Discord 風) =================
        draw_rectangle(0.0, by, sw, bh, hex(C_SIDE, 1.0));
        // 下に、通話中だけ出る「音声接続」のパネル (Discord と同じ位置・同じ作り)
        let dock_h = if self.social.in_call { 42.0 * u } else { 0.0 };
        let list_h_side = bh - dock_h;
        let mut ents: Vec<Ent> = vec![Ent::Head("チャンネル")];
        for i in 0..CHANNELS.len() {
            ents.push(Ent::Chan(i));
        }
        ents.push(Ent::Head("ボイスチャンネル"));
        for r in 0..VC_ROOMS {
            ents.push(Ent::Room(r));
            // その部屋にいる人 (Discord と同じく、部屋の下にインデントして並べる)
            if self.social.cur_vc == Some(r) {
                for k in 0..self.social.members.len() {
                    ents.push(Ent::Member(k));
                }
            }
        }
        let row_h = |e: &Ent| match e {
            Ent::Head(_) => 30.0,
            Ent::Chan(_) => 28.0,
            Ent::Room(_) => 28.0,
            Ent::Member(_) => 26.0,
        } * u;
        let total: f32 = ents.iter().map(row_h).sum::<f32>() + 8.0 * u;
        let over_side = m.x < sw && m.y > by && m.y < by + list_h_side;
        if over_side {
            let wheel = mouse_wheel().1;
            if wheel != 0.0 {
                self.side_scroll -= wheel.signum() * 40.0 * u;
            }
        }
        self.side_scroll = self.side_scroll.clamp(0.0, (total - list_h_side).max(0.0));
        let mut y = by + 4.0 * u - self.side_scroll;
        let me = self.social.me.clone().unwrap_or_default();
        let members = self.social.members.clone();
        for e in &ents {
            let rh = row_h(e);
            let visible = y + rh > by && y < by + list_h_side;
            if visible {
                let r = Rect::new(0.0, y, sw, rh);
                let hot = r.contains(m) && over_side;
                match *e {
                    Ent::Head(t) => {
                        if t == "チャンネル" {
                            icon_chat(16.0 * u, y + rh * 0.62, 5.5 * u, hex(0xffffff, 0.6));
                        } else {
                            speaker_icon(16.0 * u, y + rh * 0.62, 5.5 * u, hex(0xffffff, 0.6));
                        }
                        text_l(t, 30.0 * u, y + rh * 0.8, 10.5 * u, hex(0xffffff, 0.6));
                    }
                    Ent::Chan(i) => {
                        let on = i == self.chan;
                        if on {
                            draw_rectangle(r.x, r.y, r.w, r.h, hex(0xffffff, 0.09));
                            draw_rectangle(r.x, r.y, 3.0 * u, r.h, hex(NPINK, 1.0));
                        } else if hot {
                            draw_rectangle(r.x, r.y, r.w, r.h, hex(0xffffff, 0.05));
                        }
                        text_l(&format!("#{}", CHANNELS[i]), 18.0 * u, y + rh * 0.68, 13.0 * u, if on { WHITE } else { hex(NPINK, 0.95) });
                        if click && hot {
                            self.chan = i;
                            self.scroll = 0.0;
                            self.social.prioritize_chan(i);
                        }
                    }
                    Ent::Room(n) => {
                        let inroom = self.social.cur_vc == Some(n);
                        if hot {
                            draw_rectangle(r.x, r.y, r.w, r.h, hex(0xffffff, 0.07));
                        }
                        speaker_icon(26.0 * u, y + rh * 0.5, 5.5 * u, if inroom { hex(NMINT, 1.0) } else { hex(0xffffff, 0.55) });
                        text_l(&format!("Room{}", n + 1), 42.0 * u, y + rh * 0.68, 13.0 * u, if inroom { WHITE } else { hex(0xffffff, 0.75) });
                        if click && hot {
                            // クリックで入室 (Discord と同じ)。入っている部屋をもう一度押すと、抜ける
                            if inroom {
                                self.social.leave_voice();
                            } else {
                                self.social.join_voice(n);
                            }
                        }
                    }
                    Ent::Member(k) => {
                        if let Some(mem) = members.get(k) {
                            self.draw_avatar(mem.id, &mem.name, 40.0 * u, y + 3.0 * u, 20.0 * u);
                            if mem.speaking {
                                draw_circle_lines(50.0 * u, y + 13.0 * u, 12.5 * u, 2.2, hex(NMINT, 1.0));
                            }
                            let right = if mem.deafened || mem.muted { 36.0 } else { 12.0 };
                            let nm = fit_text(&mem.name, 11.5 * u, sw - 74.0 * u - right * u);
                            text_l(&nm, 68.0 * u, y + rh * 0.68, 11.5 * u, if mem.speaking { WHITE } else { hex(0xffffff, 0.72) });
                            // ミュート / スピーカーミュートの印 (名前の右)
                            if mem.deafened {
                                headphone_icon(sw - 20.0 * u, y + rh * 0.5, 5.0 * u, hex(0xffffff, 0.8), true);
                            } else if mem.muted {
                                mic_icon(sw - 20.0 * u, y + rh * 0.5, 5.0 * u, hex(0xffffff, 0.8), true);
                            }
                            let _ = &me;
                        }
                    }
                }
            }
            y += rh;
        }
        if !self.social.note.is_empty() {
            draw_rectangle(0.0, by + list_h_side - 22.0 * u, sw, 22.0 * u, hex(C_SIDE, 0.95));
            text_l(&fit_text(&self.social.note, 9.5 * u, sw - 20.0 * u), 10.0 * u, by + list_h_side - 7.0 * u, 9.5 * u, hex(0xff8a9a, 1.0));
        }
        // ---- 音声接続のパネル (Discord 風: 緑の「音声接続」+ 切断 / 自分の名前 + マイク・スピーカー)
        if dock_h > 0.0 {
            let dy = by + bh - dock_h;
            draw_rectangle(0.0, dy, sw, dock_h, hex(0x120f14, 1.0));
            draw_rectangle(0.0, dy, sw, 1.0, hex(0xffffff, 0.08));
            // 2 行目: 自分のアイコンと名前 + マイク / スピーカー
            let my = dy + 4.0 * u;
            let my_id = self.social.me_id();
            self.draw_avatar(my_id, &me, 10.0 * u, my + 3.0 * u, 26.0 * u);
            text_l(&fit_text(&me, 11.5 * u, sw - 130.0 * u), 42.0 * u, my + 14.0 * u, 11.5 * u, WHITE);
            text_l(if self.social.muted { "ミュート中" } else { "オンライン" }, 42.0 * u, my + 27.0 * u, 9.0 * u, hex(0xffffff, 0.45));
            let mut bx = sw - 10.0 * u;
            for (kind, off) in [(1, self.social.deafened), (0, self.social.muted)] {
                let rb = Rect::new(bx - 30.0 * u, my + 3.0 * u, 30.0 * u, 28.0 * u);
                let hot = rb.contains(m);
                draw_rectangle(rb.x, rb.y, rb.w, rb.h, if off { hex(0xff5d73, 0.25) } else if hot { hex(0xffffff, 0.14) } else { hex(0xffffff, 0.05) });
                if kind == 0 {
                    mic_icon(rb.x + rb.w * 0.5, rb.y + rb.h * 0.5, 5.5 * u, if off { hex(0xff5d73, 1.0) } else { WHITE }, off);
                } else {
                    headphone_icon(rb.x + rb.w * 0.5, rb.y + rb.h * 0.5, 5.5 * u, if off { hex(0xff5d73, 1.0) } else { WHITE }, off);
                }
                if click && hot {
                    if kind == 0 {
                        self.social.set_mute(!self.social.muted);
                    } else {
                        self.social.set_deaf(!self.social.deafened);
                    }
                }
                bx = rb.x - 4.0 * u;
            }
        }

        // ================= 右: メッセージ =================
        let mx0 = sw + 14.0 * u;
        let list_top = by + 4.0 * u;
        let list_h = bh - input_h - bar_h - 6.0 * u;
        // 列: 時刻 | アイコン | 名前 (右そろえ) | 本文
        let c_av = mx0 + 46.0 * u;
        let c_name_r = c_av + 26.0 * u + 140.0 * u;
        let c_text = c_name_r + 14.0 * u;
        let size = 12.5 * u;
        let lh = 20.0 * u;
        let text_w_max = (w - 22.0 * u - c_text).max(160.0 * u);

        struct Row {
            first: bool,
            time: String,
            name: String,
            id: u64,
            col: Color,
            text: String,
            mine: bool,
            stripe: bool,
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut mi = 0usize;
        for msg in self.social.msgs.iter().filter(|x| x.chan == self.chan) {
            set_zh_hint(true);
            let wrapped = wrap(&msg.text, size, text_w_max);
            set_zh_hint(false);
            for (i, l) in wrapped.into_iter().enumerate() {
                rows.push(Row { first: i == 0, time: format!("{:02}:{:02}", msg.at.0, msg.at.1), name: msg.author.clone(), id: msg.author_id, col: name_color(&msg.author), text: l, mine: msg.mine, stripe: mi % 2 == 1 });
            }
            mi += 1;
        }
        let total_h = rows.len() as f32 * lh;
        let max_scroll = (total_h - list_h).max(0.0);
        let over_main = m.x > sw && m.y > by && m.y < by + bh - input_h - bar_h;
        if over_main {
            let wheel = mouse_wheel().1;
            if wheel != 0.0 {
                self.scroll = (self.scroll + wheel.signum() * 3.0 * lh).clamp(0.0, max_scroll);
            }
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        let bottom = list_top + list_h + self.scroll;
        let mut yy = bottom - total_h;
        for r in &rows {
            if yy + lh > list_top && yy < list_top + list_h {
                if r.stripe {
                    draw_rectangle(sw + 6.0 * u, yy, w - sw - 12.0 * u, lh, hex(0xffffff, 0.04));
                }
                if r.first {
                    text_l(&r.time, mx0, yy + lh * 0.72, 10.0 * u, hex(0xffffff, 0.3));
                    let nm = fit_text(&r.name, 12.0 * u, 118.0 * u);
                    let nx = c_name_r - text_w(&nm, 12.0 * u);
                    self.draw_avatar(r.id, &r.name, (nx - 24.0 * u).max(c_av), yy + 1.0 * u, lh - 2.0 * u);
                    text_r(&nm, c_name_r, yy + lh * 0.72, 12.0 * u, r.col);
                }
                set_zh_hint(true);
                text_l(&r.text, c_text, yy + lh * 0.72, size, if r.mine { hex(0xffffff, 1.0) } else { hex(0xffffff, 0.9) });
                set_zh_hint(false);
            }
            yy += lh;
        }
        if rows.is_empty() {
            text_l("まだメッセージはありません。最初のひとことをどうぞ！", mx0, by + 30.0 * u, 12.0 * u, hex(0xffffff, 0.4));
        }
        // スクロールバー (osu! と同じ細い縦のバー)
        if total_h > list_h {
            let th = (list_h * list_h / total_h).max(24.0 * u);
            let ty = list_top + (list_h - th) * (1.0 - self.scroll / max_scroll.max(1.0));
            draw_rectangle(w - 10.0 * u, list_top, 4.0 * u, list_h, hex(0xffffff, 0.06));
            draw_rectangle(w - 10.0 * u, ty, 4.0 * u, th, hex(0xffffff, 0.35));
        }

        // ================= 入力欄 =================
        let iy = by + bh - input_h;
        draw_rectangle(sw, iy, w - sw, input_h, hex(C_INPUT, 1.0));
        let label = format!("#{} で会話中", CHANNELS[self.chan]);
        text_r(&fit_text(&label, 11.0 * u, 170.0 * u), c_name_r, iy + input_h * 0.62, 11.0 * u, hex(0xffffff, 0.4));
        draw_rectangle(c_text - 8.0 * u, iy + 9.0 * u, 1.5, input_h - 18.0 * u, hex(0xffffff, 0.35));
        let joined = self.social.chan_joined(self.chan);
        let readonly = !joined;
        if readonly {
            text_l("チャンネルに参加しています…", c_text, iy + input_h * 0.64, 12.0 * u, hex(0xffffff, 0.35));
        } else if self.input.is_empty() {
            text_l("メッセージを入力…", c_text, iy + input_h * 0.64, 12.5 * u, hex(0xffffff, 0.35));
        } else {
            text_l(&fit_tail(&self.input, 13.0 * u, w - c_text - 30.0 * u), c_text, iy + input_h * 0.64, 13.0 * u, WHITE);
        }
        if !readonly {
            let shown = if self.input.is_empty() { String::new() } else { fit_tail(&self.input, 13.0 * u, w - c_text - 30.0 * u) };
            let cx = c_text + text_w(&shown, 13.0 * u);
            ime_at(cx, iy + input_h * 0.64);
            if (get_time() * 2.0) as i64 % 2 == 0 {
                draw_rectangle(cx + 2.0 * u, iy + 10.0 * u, 1.6, input_h - 20.0 * u, hex(0xffffff, 0.9));
            }
            self.type_input(dt);
        }
    }

    fn type_input(&mut self, dt: f32) {
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        while let Some(c) = get_char_pressed() {
            if !c.is_control() && !ctrl && self.input.chars().count() < 300 {
                self.input.push(c);
            }
        }
        if ctrl && is_key_pressed(KeyCode::V) {
            if let Some(s) = macroquad::miniquad::window::clipboard_get() {
                self.input.extend(s.chars().filter(|c| !c.is_control()).take(300));
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            self.bs_t = 0.4;
            self.input.pop();
        } else if is_key_down(KeyCode::Backspace) {
            self.bs_t -= dt;
            if self.bs_t <= 0.0 {
                self.bs_t = 0.04;
                self.input.pop();
            }
        }
        if is_key_pressed(KeyCode::Enter) && !self.input.trim().is_empty() {
            let t = std::mem::take(&mut self.input);
            self.social.send(self.chan, &t);
            self.scroll = 0.0;
        }
    }
}
