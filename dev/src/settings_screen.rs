//! 設定: 左から出てくるサイドバー (osu! と同じ)。カテゴリ + 検索 + スクロールする項目。
//! ロビー・ホーム・プレイの一時停止から開ける。マウス (スライダーのドラッグ・スイッチ・選択肢) とキーで操作する
use crate::gfx::*;
use crate::settings::{self, Settings};
use crate::Go;
use macroquad::prelude::*;
use std::time::Instant;

#[derive(Clone, Copy)]
enum Kind {
    /// 値は min..=max を step 刻み。表示は value/div (div=10 なら小数 1 桁) + 単位
    Slider { min: i32, max: i32, step: i32, div: i32, unit: &'static str },
    Toggle,
    Choice(&'static [&'static str]),
    /// ドロップダウン (選択肢が多いもの)
    Dropdown(&'static [&'static str]),
    /// レーンのキー割り当て (6 つのボタン。押してからキーを押す)
    Keys,
    /// 音補正 (ms): ボタン + メトロノームのタップ計測
    Offset,
}

struct Row {
    cat: usize,
    label: &'static str,
    hint: &'static str,
    kind: Kind,
    get: fn(&Settings) -> i32,
    set: fn(&mut Settings, i32),
}

const CATS: [&str; 5] = ["全般", "ゲームプレイ", "オーディオ", "グラフィック", "ユーザー"];
const USER: usize = 4;
const RES_NAMES: [&str; 11] = ["画面いっぱい", "1280×720", "1366×768", "1600×900", "1920×1080", "1920×1200", "2560×1080", "2560×1440", "3440×1440", "3840×1600", "3840×2160"];
const TICK: f32 = 0.6; // メトロノームの間隔 (秒)

static ROWS: [Row; 21] = [
    Row { cat: 0, label: "起動時にランダムな曲を流す", hint: "オフなら、最初の曲から", kind: Kind::Toggle, get: |s| s.random_start as i32, set: |s, v| s.random_start = v != 0 },
    Row { cat: 0, label: "ホームで曲を自動で次へ進める", hint: "オフなら同じ曲をくり返す (曲選択では常にくり返し)", kind: Kind::Toggle, get: |s| s.auto_next as i32, set: |s, v| s.auto_next = v != 0 },
    Row { cat: 0, label: "Discord にアクティビティを表示", hint: "遊んでいる曲やいまの画面を、Discord のステータスに出します", kind: Kind::Toggle, get: |s| s.discord_presence as i32, set: |s, v| s.discord_presence = v != 0 },
    Row { cat: 0, label: "FPS を表示", hint: "画面の左下に出す", kind: Kind::Toggle, get: |s| s.show_fps as i32, set: |s, v| s.show_fps = v != 0 },
    Row { cat: 1, label: "ノーツ速度", hint: "大きいほど速く流れます (最大 20.0)", kind: Kind::Slider { min: 20, max: 200, step: 5, div: 10, unit: "" }, get: |s| s.speed10 as i32, set: |s, v| s.speed10 = v as u32 },
    Row { cat: 1, label: "キー割り当て", hint: "ボタンを押してから、割り当てたいキーを押す (Esc でやめる)", kind: Kind::Keys, get: |_| 0, set: |_, _| {} },
    Row { cat: 1, label: "背景の暗さ", hint: "プレイ中の背景を暗くする度合い", kind: Kind::Slider { min: 0, max: 100, step: 5, div: 1, unit: "%" }, get: |s| s.bg_dim as i32, set: |s, v| s.bg_dim = v as u32 },
    Row { cat: 1, label: "判定の文字を表示", hint: "PERFECT / GREAT などの文字", kind: Kind::Toggle, get: |s| s.show_judge as i32, set: |s, v| s.show_judge = v != 0 },
    Row { cat: 1, label: "開始時にキーを表示", hint: "プレイ開始のとき、レーンにキー割り当てをうっすら出す", kind: Kind::Toggle, get: |s| s.show_keys as i32, set: |s, v| s.show_keys = v != 0 },
    Row { cat: 2, label: "曲の音量", hint: "ロビーとプレイで流れる曲 (BGM) の音量", kind: Kind::Slider { min: 0, max: 100, step: 5, div: 1, unit: "%" }, get: |s| s.volume as i32, set: |s, v| s.volume = v as u32 },
    Row { cat: 2, label: "ヒット音の音量", hint: "ノーツを叩いたときの音 (SPACE でもう一度聞けます)", kind: Kind::Slider { min: 0, max: 100, step: 5, div: 1, unit: "%" }, get: |s| s.hit_volume as i32, set: |s, v| s.hit_volume = v as u32 },
    Row { cat: 2, label: "フォーカスが外れたら音量を下げる", hint: "別のウィンドウを触っている間、曲の音量を少し下げます", kind: Kind::Toggle, get: |s| s.dim_unfocused as i32, set: |s, v| s.dim_unfocused = v != 0 },
    Row { cat: 2, label: "メニュー効果音の音量", hint: "クリックやホバーなど、メニューの音", kind: Kind::Slider { min: 0, max: 100, step: 5, div: 1, unit: "%" }, get: |s| s.sfx_volume as i32, set: |s, v| s.sfx_volume = v as u32 },
    Row { cat: 2, label: "音補正", hint: "メトロノームに合わせて SPACE を 3 回以上押し、Enter で反映", kind: Kind::Offset, get: |s| s.offset_ms, set: |s, v| s.offset_ms = v },
    Row { cat: 3, label: "画質", hint: "低: 背景の演出と動画の解像度を減らします (重いとき用)", kind: Kind::Choice(&["低", "中", "高"]), get: |s| s.quality as i32, set: |s, v| s.quality = v as u8 },
    Row { cat: 3, label: "解像度", hint: "ウィンドウ: 大きさ / ボーダーレス: 画面の中央にその大きさで表示 / 全画面: 画面いっぱい", kind: Kind::Dropdown(&RES_NAMES), get: |s| s.resolution as i32, set: |s, v| s.resolution = v as u8 },
    Row { cat: 3, label: "FPS の上限", hint: "制限なし = 画面のリフレッシュレートに合わせる", kind: Kind::Dropdown(&["制限なし", "30", "60", "120", "144", "240"]), get: |s| s.fps_cap as i32, set: |s, v| s.fps_cap = v as u8 },
    Row { cat: 3, label: "アンチエイリアス", hint: "ふちのギザギザをなめらかにします。重いときは「なし」に (次に起動したときから)", kind: Kind::Dropdown(&["なし", "2 倍", "4 倍"]), get: |s| s.msaa as i32, set: |s, v| s.msaa = v as u8 },
    Row { cat: 3, label: "曲選択のビジュアライザー", hint: "左下の、拍に合わせて跳ねるバー", kind: Kind::Toggle, get: |s| s.visualizer as i32, set: |s, v| s.visualizer = v != 0 },
    Row { cat: 3, label: "表示", hint: "ウィンドウ / 枠なしで画面いっぱい / 全画面", kind: Kind::Choice(&["ウィンドウ", "ボーダーレス", "全画面"]), get: |s| s.display as i32, set: |s, v| s.display = v as u8 },
    Row { cat: 3, label: "ロビーの背景を動かす", hint: "マウスに合わせて背景が少しずれます", kind: Kind::Toggle, get: |s| s.parallax as i32, set: |s, v| s.parallax = v != 0 },
];

pub struct SettingsScreen {
    /// true ならサイドバーの後ろに背景を描く (プレイの一時停止から開いたとき)
    standalone: bool,
    open: f32,
    cat: usize,
    query: String,
    focus: bool,
    bs_t: f32,
    scroll: f32,
    sel: usize,
    drag: Option<usize>,
    // 音補正のタップ計測
    sink: Option<rodio::stream::MixerDeviceSink>,
    t0: Instant,
    last_tick: i64,
    flash: f32,
    taps: Vec<f32>,
    msg: String,
    hits: Option<crate::hitsound::HitSounds>,
    /// 音補正の専用メニューを開いているか (メトロノームが鳴り、曲は止まる)
    offset_open: bool,
    /// 開いているドロップダウン (項目の番号) と、その見出しボタンの位置
    dd: Option<usize>,
    /// キー割り当てで、いま入力を待っているレーン
    listen: Option<usize>,
    dd_rect: Rect,
}

impl SettingsScreen {
    pub fn new(_from: Option<usize>) -> Self {
        SettingsScreen { standalone: false, open: 0.0, cat: std::env::var("KC_SETCAT").ok().and_then(|s| s.parse().ok()).unwrap_or(0), query: String::new(), focus: false, bs_t: 0.0, scroll: 0.0, sel: 0, drag: None, sink: None, t0: Instant::now(), last_tick: -1, flash: 0.0, taps: Vec::new(), msg: String::new(), hits: None, offset_open: std::env::var("KC_OFFSET").is_ok(), dd: None, listen: None, dd_rect: Rect::new(0.0, 0.0, 0.0, 0.0) }
    }

    /// プレイの一時停止から開く (背景も自分で描く)
    pub fn new_standalone() -> Self {
        let mut s = Self::new(None);
        s.standalone = true;
        s
    }

    /// 音補正の項目が見えている間 (メトロノームが鳴る間) は、曲を止めたい
    pub fn metronome_active(&self) -> bool {
        self.offset_open
    }

    fn visible(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        (0..ROWS.len()).filter(|i| if q.is_empty() { ROWS[*i].cat == self.cat } else { ROWS[*i].label.to_lowercase().contains(&q) || ROWS[*i].hint.to_lowercase().contains(&q) }).collect()
    }

    fn row_h(k: Kind) -> f32 {
        match k {
            Kind::Slider { .. } => 56.0,
            Kind::Toggle => 44.0,
            Kind::Choice(items) => 70.0 + ((items.len() as f32 / 3.0).ceil().max(1.0) - 1.0) * 34.0,
            Kind::Dropdown(_) => 44.0,
            Kind::Keys => 78.0,
            Kind::Offset => 44.0,
        }
    }

    /// メトロノームの「カチッ」。短い高音 (1200Hz) + 低音 (300Hz) を重ねて、BGM がなくても聞き取りやすくする
    fn click_sound(&mut self) {
        crate::sfx::play_v("metronomehigh", 1.0);
        if true {
            return;
        }
        if self.sink.is_none() {
            self.sink = rodio::DeviceSinkBuilder::open_default_sink().ok();
        }
        let Some(sink) = &self.sink else { return };
        let rate = 44100u32;
        let n = (rate as f32 * 0.09) as usize;
        let tau = std::f32::consts::TAU;
        let data: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let env = (1.0 - i as f32 / n as f32).powi(2);
                ((t * 1200.0 * tau).sin() * 0.6 + (t * 300.0 * tau).sin() * 0.5) * env * 0.9
            })
            .collect();
        let p = rodio::Player::connect_new(sink.mixer());
        p.set_volume((settings::volume() * 1.2).max(0.35));
        p.append(rodio::buffer::SamplesBuffer::new(std::num::NonZero::new(1u16).unwrap(), std::num::NonZero::new(rate).unwrap(), data));
        p.detach();
    }

    fn clamp(k: Kind, v: i32) -> i32 {
        match k {
            Kind::Slider { min, max, .. } => v.clamp(min, max),
            Kind::Toggle => (v != 0) as i32,
            Kind::Choice(items) => v.clamp(0, items.len() as i32 - 1),
            Kind::Dropdown(items) => v.clamp(0, items.len() as i32 - 1),
            Kind::Keys => 0,
            Kind::Offset => v.clamp(-500, 500),
        }
    }

    /// 値を変える (保存・ヒット音の試聴・表示方式の切り替えもここで)
    fn apply(&mut self, ri: usize, v: i32) {
        let r = &ROWS[ri];
        let v = Self::clamp(r.kind, v);
        let old = (r.get)(&settings::get());
        if v == old {
            return;
        }
        settings::set(|s| (r.set)(s, v));
        match r.kind {
            Kind::Toggle => crate::sfx::play(if v != 0 { "check-on" } else { "check-off" }),
            Kind::Slider { .. } => {
                if r.label != "ヒット音の音量" && r.label != "曲の音量" {
                    crate::sfx::play_v("sliderbar", 0.6);
                }
            }
            Kind::Choice(_) | Kind::Dropdown(_) => crate::sfx::play("click-short-confirm"),
            _ => {}
        }
        match r.label {
            "ヒット音の音量" | "ヒット音の種類" => self.play_hit(),
            "表示" => {
                crate::display::apply(v as u8);
                if v == 0 {
                    crate::display::apply_resolution(settings::get().resolution);
                }
            }
            "解像度" => crate::display::apply_resolution(v as u8),
            _ => {}
        }
    }

    fn play_hit(&mut self) {
        let hs = self.hits.get_or_insert_with(crate::hitsound::HitSounds::new);
        hs.play(1, 1.0);
        hs.play(4, 0.8);
    }

    pub fn frame(&mut self, dt: f32, t: f64) -> Option<Go> {
        let (w, h) = (screen_width(), screen_height());
        let u = h / 720.0;
        let mut close = false;
        self.open = damp(self.open, 1.0, 12.0, dt);
        self.flash = damp(self.flash, 0.0, 8.0, dt);
        let el = self.t0.elapsed().as_secs_f32();
        let vis = self.visible();
        if self.sel >= vis.len() {
            self.sel = vis.len().saturating_sub(1);
        }

        // ---- メトロノーム (音補正の項目が見えているときだけ)
        let tick = (el / TICK) as i64;
        if self.metronome_active() && tick != self.last_tick {
            self.last_tick = tick;
            self.click_sound();
            self.flash = 1.0;
        }

        // ---- レイアウト
        let ia = smooth(self.open);
        let (cw, pw) = (150.0 * u, 540.0 * u);
        let px = -(1.0 - ia) * pw;
        let y0 = 34.0 * u;
        let cx = px + cw; // 内容の左端
        let cwid = pw - cw;
        let m = vec2(mouse_position().0, mouse_position().1);
        let click = is_mouse_button_pressed(MouseButton::Left);
        let (m_real, click_real) = (m, click);
        let dd0 = self.dd;
        let m = if self.offset_open || dd0.is_some() { vec2(-9999.0, -9999.0) } else { m };
        let click = click && !self.offset_open && dd0.is_none();
        let inside = m.x < px + pw && m.y > y0;
        let st = settings::get();

        // ---- 入力 (キー)
        let modal = self.offset_open;
        if self.focus {
            ime_at(cx + 46.0 * u + text_w(&self.query, 12.5 * u), y0 + 44.0 * u);
        }
        if modal {
            // 音補正メニュー: メトロノームに合わせて SPACE → 平均のずれが補正値の目安。Enter で反映、←→ で ±1ms (Shift で ±10ms)
            let oi = ROWS.iter().position(|r| matches!(r.kind, Kind::Offset)).unwrap();
            let cur = (ROWS[oi].get)(&st);
            if is_key_pressed(KeyCode::Space) {
                let mut d = el % TICK;
                if d > TICK * 0.5 {
                    d -= TICK;
                }
                self.taps.push(d * 1000.0);
                if self.taps.len() > 8 {
                    self.taps.remove(0);
                }
            }
            if is_key_pressed(KeyCode::Enter) && self.taps.len() >= 3 {
                let avg = (self.taps.iter().sum::<f32>() / self.taps.len() as f32).round() as i32;
                self.apply(oi, avg);
                self.msg = format!("{:+} ms を適用しました", avg);
                self.taps.clear();
            }
            let big = if is_key_down(KeyCode::LeftShift) { 10 } else { 1 };
            let dir = is_key_pressed(KeyCode::Right) as i32 - is_key_pressed(KeyCode::Left) as i32;
            if dir != 0 {
                self.apply(oi, cur + dir * big);
            }
            if is_key_pressed(KeyCode::Backspace) {
                self.apply(oi, 0);
                self.taps.clear();
            }
            if is_key_pressed(KeyCode::Escape) {
                self.offset_open = false;
                self.taps.clear();
                self.msg.clear();
            }
        }
        if self.focus && !modal {
            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            while let Some(c) = get_char_pressed() {
                if !c.is_control() && !ctrl && self.query.chars().count() < 40 {
                    self.query.push(c);
                    self.scroll = 0.0;
                }
            }
            if ctrl && is_key_pressed(KeyCode::V) {
                if let Some(s) = macroquad::miniquad::window::clipboard_get() {
                    self.query.extend(s.chars().filter(|c| !c.is_control()).take(40));
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                self.bs_t = 0.4;
                self.query.pop();
            } else if is_key_down(KeyCode::Backspace) {
                self.bs_t -= dt;
                if self.bs_t <= 0.0 {
                    self.bs_t = 0.04;
                    self.query.pop();
                }
            }
            if is_key_pressed(KeyCode::Enter) {
                self.focus = false;
            }
        }
        if self.listen.is_some() {
            // キー割り当ての入力待ち: 押されたキーを割り当てる (Esc でやめる)
            if is_key_pressed(KeyCode::Escape) {
                self.listen = None;
            } else if let Some(k) = get_last_key_pressed() {
                if settings::key_ok(k) {
                    let l = self.listen.take().unwrap();
                    settings::set(|s| {
                        if let Some(o) = s.keys.iter().position(|x| *x == k) {
                            s.keys[o] = s.keys[l];
                        }
                        s.keys[l] = k;
                    });
                    crate::sfx::play("key-confirm");
                }
            }
        } else if dd0.is_some() && is_key_pressed(KeyCode::Escape) {
            self.dd = None;
        } else if !modal && is_key_pressed(KeyCode::Escape) {
            if self.focus && !self.query.is_empty() {
                self.query.clear();
            } else if self.focus {
                self.focus = false;
            } else {
                close = true;
            }
        }
        if !self.focus && !modal && dd0.is_none() && self.listen.is_none() && !vis.is_empty() {
            if is_key_pressed(KeyCode::Up) {
                self.sel = (self.sel + vis.len() - 1) % vis.len();
            }
            if is_key_pressed(KeyCode::Down) {
                self.sel = (self.sel + 1) % vis.len();
            }
            let dir = is_key_pressed(KeyCode::Right) as i32 - is_key_pressed(KeyCode::Left) as i32;
            let big = if is_key_down(KeyCode::LeftShift) { 10 } else { 1 };
            let ri = vis[self.sel];
            let cur = (ROWS[ri].get)(&st);
            if dir != 0 {
                match ROWS[ri].kind {
                    Kind::Slider { step, .. } => self.apply(ri, cur + dir * step),
                    Kind::Toggle => self.apply(ri, 1 - cur),
                    Kind::Choice(_) | Kind::Dropdown(_) => self.apply(ri, cur + dir),
                    Kind::Keys => {}
                    Kind::Offset => self.apply(ri, cur + dir * big),
                }
            }
            if matches!(ROWS[ri].kind, Kind::Slider { .. }) && is_key_pressed(KeyCode::Space) && ROWS[ri].label == "ヒット音の音量" {
                self.play_hit();
            }
        }

        // ---- マウス: ホイールでスクロール、外側クリックで閉じる、カテゴリ選択
        let wheel = mouse_wheel().1;
        if inside && m.x > cx && wheel != 0.0 {
            self.scroll -= wheel.signum() * 46.0 * u;
        }
        if click && self.open > 0.6 && m.x > px + pw && m.y > y0 {
            close = true;
        }
        if !is_mouse_button_down(MouseButton::Left) {
            self.drag = None;
        }

        // ---- 描画
        if self.standalone {
            background(t, 0.0, hex(NVIOLET, 1.0));
        }
        draw_rectangle(px + pw, y0, w - px - pw, h - y0, hex(0x000000, 0.38 * ia));
        draw_rectangle(px, y0, cw, h - y0, hex(0x15111b, 0.98));
        draw_rectangle(px + cw, y0, cwid, h - y0, hex(0x1d1824, 0.98));
        draw_line(px + pw, y0, px + pw, h, 1.0, hex(0xffffff, 0.08));

        // 左のカテゴリ
        for (i, name) in CATS.iter().enumerate() {
            let r = Rect::new(px, y0 + 12.0 * u + i as f32 * 42.0 * u, cw, 40.0 * u);
            let on = self.query.is_empty() && self.cat == i;
            let hot = r.contains(m);
            if on {
                draw_rectangle(r.x, r.y, r.w, r.h, hex(0xffffff, 0.07));
                draw_rectangle(r.x, r.y + 6.0 * u, 3.0 * u, r.h - 12.0 * u, hex(NPINK, 1.0));
            } else if hot {
                draw_rectangle(r.x, r.y, r.w, r.h, hex(0xffffff, 0.04));
            }
            let a = if on || hot { 1.0 } else { 0.7 };
            let (ix, iy) = (r.x + 24.0 * u, r.y + r.h * 0.5);
            let ic = hex(0xffffff, a);
            match i {
                0 => icon_gear(ix, iy, 7.5 * u, ic),
                1 => icon_play(ix, iy, 7.5 * u, ic),
                2 => {
                    draw_rectangle(ix - 7.0 * u, iy - 3.0 * u, 5.0 * u, 6.0 * u, ic);
                    draw_triangle(vec2(ix - 2.0 * u, iy - 3.0 * u), vec2(ix - 2.0 * u, iy + 3.0 * u), vec2(ix + 4.0 * u, iy + 7.0 * u), ic);
                    draw_triangle(vec2(ix - 2.0 * u, iy - 3.0 * u), vec2(ix + 4.0 * u, iy - 7.0 * u), vec2(ix + 4.0 * u, iy + 7.0 * u), ic);
                }
                3 => {
                    draw_rectangle_lines(ix - 8.0 * u, iy - 6.0 * u, 16.0 * u, 11.0 * u, 2.0, ic);
                    draw_line(ix - 4.0 * u, iy + 8.0 * u, ix + 4.0 * u, iy + 8.0 * u, 2.0, ic);
                }
                _ => {
                    draw_circle(ix, iy - 3.0 * u, 4.0 * u, ic);
                    draw_circle_lines(ix, iy + 9.0 * u, 7.0 * u, 2.0, ic);
                }
            }
            text_l(name, r.x + 44.0 * u, r.y + 25.0 * u, 12.5 * u, hex(0xffffff, a));
            if click && hot {
                self.cat = i;
                crate::sfx::play("click-short");
                self.query.clear();
                self.scroll = 0.0;
                self.sel = 0;
            }
        }

        // 内容 (スクロールする)
        let top = y0 + 52.0 * u;
        let view_h = h - top;
        let title = if self.query.is_empty() { CATS[self.cat].to_string() } else { format!("「{}」の検索結果", self.query) };
        let mut total = 40.0 * u;
        for i in &vis {
            total += (Self::row_h(ROWS[*i].kind) + 6.0) * u;
        }
        if self.cat == USER && self.query.is_empty() {
            total = 260.0 * u;
        }
        self.scroll = self.scroll.clamp(0.0, (total - view_h).max(0.0));
        let mut y = top - self.scroll;
        text_l(&title, cx + 18.0 * u, y + 28.0 * u, 18.0 * u, hex(0xffffff, 1.0));
        y += 40.0 * u;
        let rx = cx + 12.0 * u;
        let rw = cwid - 24.0 * u;

        if self.cat == USER && self.query.is_empty() {
            let (ax, ay, asz) = (rx + 6.0 * u, y + 6.0 * u, 64.0 * u);
            rrect_tex(&tex(TEX_CHIBI), ax, ay, asz, asz, 10.0 * u, (0.25, 0.09, 0.75, 0.59), WHITE);
            rrect_line(ax, ay, asz, asz, 10.0 * u, 1.5, hex(0xffffff, 0.5));
            text_l("Guest", ax + asz + 14.0 * u, ay + 28.0 * u, 18.0 * u, WHITE);
            text_l("ログインは準備中です", ax + asz + 14.0 * u, ay + 50.0 * u, 11.5 * u, hex(0xffffff, 0.55));
            text_l("kawaiicyber  v0.1", rx + 6.0 * u, ay + 100.0 * u, 12.0 * u, hex(0xffffff, 0.6));
            text_l("曲データ: scores フォルダの .kawaiicy", rx + 6.0 * u, ay + 122.0 * u, 11.0 * u, hex(0xffffff, 0.4));
        }

        for (vi, ri) in vis.iter().enumerate() {
            let r = &ROWS[*ri];
            let rh = Self::row_h(r.kind) * u;
            let cur = (r.get)(&st);
            let box_ = Rect::new(rx, y, rw, rh);
            let on = vi == self.sel;
            draw_rectangle(box_.x, box_.y, box_.w, box_.h, hex(0x000000, 0.28));
            if on {
                draw_rectangle(box_.x, box_.y, 3.0 * u, box_.h, hex(NPINK, 0.9));
            }
            let pad = 14.0 * u;
            // 検索結果では、どのカテゴリかも見せる
            let label = if self.query.is_empty() { r.label.to_string() } else { format!("{}  ({})", r.label, CATS[r.cat]) };
            match r.kind {
                Kind::Slider { min, max, step, div, unit } => {
                    text_l(&label, box_.x + pad, y + 17.0 * u, 12.0 * u, hex(0xffffff, 0.95));
                    let val = if div == 10 { format!("{:.1}{}", cur as f32 / 10.0, unit) } else { format!("{}{}", cur, unit) };
                    text_r(&val, box_.x + box_.w - pad, y + 17.0 * u, 12.0 * u, hex(NPINK, 1.0));
                    let (bx, by, bw) = (box_.x + pad, y + 28.0 * u, box_.w - pad * 2.0);
                    let f = (cur - min) as f32 / (max - min) as f32;
                    draw_rectangle(bx, by, bw, 5.0 * u, hex(0xffffff, 0.16));
                    draw_rectangle(bx, by, bw * f, 5.0 * u, hex(NPINK, 1.0));
                    draw_circle(bx + bw * f, by + 2.5 * u, 6.5 * u, WHITE);
                    let hit = Rect::new(bx - 6.0 * u, by - 8.0 * u, bw + 12.0 * u, 22.0 * u);
                    if click && hit.contains(m) {
                        self.drag = Some(*ri);
                        self.sel = vi;
                    }
                    if self.drag == Some(*ri) {
                        let k = ((m.x - bx) / bw).clamp(0.0, 1.0);
                        let raw = min as f32 + k * (max - min) as f32;
                        let v = ((raw / step as f32).round() as i32 * step).clamp(min, max);
                        self.apply(*ri, v);
                    }
                }
                Kind::Toggle => {
                    text_l(&label, box_.x + pad, y + 18.0 * u, 12.0 * u, hex(0xffffff, 0.95));
                    let (sx, sy, sw, sh) = (box_.x + box_.w - pad - 34.0 * u, y + 9.0 * u, 34.0 * u, 18.0 * u);
                    let onv = cur != 0;
                    draw_rectangle(sx, sy, sw, sh, if onv { hex(NPINK, 1.0) } else { hex(0xffffff, 0.18) });
                    draw_circle(if onv { sx + sw - 9.0 * u } else { sx + 9.0 * u }, sy + sh * 0.5, 6.5 * u, WHITE);
                    if click && box_.contains(m) {
                        self.sel = vi;
                        self.apply(*ri, 1 - cur);
                    }
                }
                Kind::Choice(items) => {
                    text_l(&label, box_.x + pad, y + 17.0 * u, 12.0 * u, hex(0xffffff, 0.95));
                    let cols = items.len().min(3).max(1);
                    let cwi = (box_.w - pad * 2.0 - (cols as f32 - 1.0) * 6.0 * u) / cols as f32;
                    for (i, it) in items.iter().enumerate() {
                        let (cx2, cy2) = ((i % cols) as f32, (i / cols) as f32);
                        let r2 = Rect::new(box_.x + pad + cx2 * (cwi + 6.0 * u), y + 26.0 * u + cy2 * 34.0 * u, cwi, 28.0 * u);
                        let sel = i as i32 == cur;
                        slant(r2.x, r2.y, r2.w, r2.h, 6.0 * u, if sel { hex(NPINK, 1.0) } else if r2.contains(m) { hex(0xffffff, 0.18) } else { hex(0xffffff, 0.09) });
                        text_c(it, r2.x + r2.w * 0.5 + 2.0 * u, r2.y + 19.0 * u, 12.0 * u, if sel { hex(0x2a1330, 1.0) } else { hex(0xffffff, 0.85) });
                        if click && r2.contains(m) {
                            self.sel = vi;
                            self.apply(*ri, i as i32);
                        }
                    }
                }
                Kind::Dropdown(items) => {
                    text_l(&label, box_.x + pad, y + 18.0 * u, 12.0 * u, hex(0xffffff, 0.95));
                    let bw = (box_.w * 0.46).min(210.0 * u);
                    let br = Rect::new(box_.x + box_.w - pad - bw, y + 8.0 * u, bw, 28.0 * u);
                    let hot = br.contains(m);
                    let open = self.dd == Some(*ri);
                    slant(br.x, br.y, br.w, br.h, 6.0 * u, if open { hex(NPINK, 0.35) } else if hot { hex(0xffffff, 0.18) } else { hex(0xffffff, 0.10) });
                    let cur_name = items.get(cur as usize).copied().unwrap_or("");
                    text_l(&fit_tail(cur_name, 11.5 * u, br.w - 40.0 * u), br.x + 14.0 * u, br.y + 19.0 * u, 11.5 * u, hex(0xffffff, 0.95));
                    // ▼
                    let (ax, ay) = (br.x + br.w - 20.0 * u, br.y + br.h * 0.5);
                    if open {
                        draw_triangle(vec2(ax - 5.0 * u, ay + 2.5 * u), vec2(ax + 5.0 * u, ay + 2.5 * u), vec2(ax, ay - 3.0 * u), hex(NPINK, 1.0));
                    } else {
                        draw_triangle(vec2(ax - 5.0 * u, ay - 2.5 * u), vec2(ax + 5.0 * u, ay - 2.5 * u), vec2(ax, ay + 3.0 * u), hex(0xffffff, 0.8));
                    }
                    if open {
                        self.dd_rect = br;
                    }
                    if click && br.contains(m) {
                        self.sel = vi;
                        self.dd = Some(*ri);
                        crate::sfx::play("click-short");
                        self.dd_rect = br;
                    }
                }
                Kind::Keys => {
                    text_l(&label, box_.x + pad, y + 17.0 * u, 12.0 * u, hex(0xffffff, 0.95));
                    let kn = st.keys;
                    let names = ["左サイド", "レーン1", "レーン2", "レーン3", "レーン4", "右サイド"];
                    let cwi = (box_.w - pad * 2.0 - 5.0 * 6.0 * u) / 6.0;
                    for i in 0..6 {
                        let r2 = Rect::new(box_.x + pad + i as f32 * (cwi + 6.0 * u), y + 26.0 * u, cwi, 34.0 * u);
                        let waiting = self.listen == Some(i);
                        slant(r2.x, r2.y, r2.w, r2.h, 6.0 * u, if waiting { hex(NPINK, 1.0) } else if r2.contains(m) { hex(0xffffff, 0.2) } else { hex(0xffffff, 0.10) });
                        let (txt, col) = if waiting { ("…", hex(0x2a1330, 1.0)) } else { (settings::key_name(kn[i]), WHITE) };
                        text_c(txt, r2.x + r2.w * 0.5 + 2.0 * u, r2.y + 23.0 * u, 15.0 * u, col);
                        text_c(names[i], r2.x + r2.w * 0.5, r2.y + r2.h + 11.0 * u, 8.5 * u, hex(0xffffff, 0.45));
                        if click && r2.contains(m) {
                            self.sel = vi;
                            self.listen = Some(i);
                            crate::sfx::play("click-short");
                        }
                    }
                }
                Kind::Offset => {
                    // 専用メニューを開くボタン (音量をいじっている間は曲を止めないため、別メニューにしてある)
                    text_l(&label, box_.x + pad, y + 18.0 * u, 12.0 * u, hex(0xffffff, 0.95));
                    text_l(&format!("{:+} ms", cur), box_.x + pad, y + 36.0 * u, 11.0 * u, hex(NPINK, 1.0));
                    let br = Rect::new(box_.x + box_.w - pad - 96.0 * u, y + 9.0 * u, 96.0 * u, 26.0 * u);
                    let hot = br.contains(m);
                    slant(br.x, br.y, br.w, br.h, 6.0 * u, hex(if hot { 0xff8cba } else { NPINK }, 1.0));
                    text_c("調整を開く", br.x + br.w * 0.5 + 2.0 * u, br.y + 18.0 * u, 11.5 * u, hex(0x2a1330, 1.0));
                    if click && (br.contains(m) || box_.contains(m)) {
                        self.sel = vi;
                        self.offset_open = true;
                        self.taps.clear();
                        self.msg.clear();
                        self.t0 = Instant::now();
                        self.last_tick = -1;
                    }
                }
            }
            // 説明 (選んでいる項目だけ)
            if on && !r.hint.is_empty() && !matches!(r.kind, Kind::Offset) {
                // はみ出すときは文字を小さくし、それでも長ければ末尾を省略する
                let maxw = box_.w - pad * 2.0;
                let mut sz = 10.0 * u;
                while sz > 8.0 * u && text_w(r.hint, sz) > maxw {
                    sz -= 0.5 * u;
                }
                let mut hint = r.hint.to_string();
                while text_w(&hint, sz) > maxw && hint.chars().count() > 2 {
                    hint.pop();
                    if text_w(&format!("{}…", hint), sz) <= maxw {
                        hint.push('…');
                        break;
                    }
                }
                text_l(&hint, box_.x + pad, y + rh - 6.0 * u, sz, hex(0xffffff, 0.45));
            }
            y += rh + 6.0 * u;
        }
        if vis.is_empty() && !(self.cat == USER && self.query.is_empty()) {
            text_l("見つかりませんでした", rx + 10.0 * u, y + 20.0 * u, 13.0 * u, hex(0xffffff, 0.55));
        }

        // 上の検索欄 (スクロールした項目を隠す)
        draw_rectangle(cx, y0, cwid, 50.0 * u, hex(0x1d1824, 1.0));
        let sb = Rect::new(cx + 12.0 * u, y0 + 10.0 * u, cwid - 24.0 * u, 30.0 * u);
        draw_rectangle(sb.x, sb.y, sb.w, sb.h, hex(0x0c0812, 0.9));
        if click && inside {
            self.focus = sb.contains(m);
        }
        if self.focus && !modal {
            draw_rectangle_lines(sb.x, sb.y, sb.w, sb.h, 2.0, hex(NPINK, 0.9));
        }
        draw_circle_lines(sb.x + 16.0 * u, sb.y + sb.h * 0.5 - 1.0 * u, 5.0 * u, 1.6, hex(0xffffff, 0.55));
        draw_line(sb.x + 19.5 * u, sb.y + sb.h * 0.5 + 2.5 * u, sb.x + 23.0 * u, sb.y + sb.h * 0.5 + 6.0 * u, 1.8, hex(0xffffff, 0.55));
        let tx = sb.x + 34.0 * u;
        if self.query.is_empty() {
            text_l("検索キーワードを入力", tx, sb.y + 20.0 * u, 12.5 * u, hex(0xffffff, 0.4));
        } else {
            text_l(&fit_tail(&self.query, 12.5 * u, sb.w - 50.0 * u), tx, sb.y + 20.0 * u, 12.5 * u, hex(0xffffff, 0.95));
        }
        if self.focus && (t * 2.0) as i64 % 2 == 0 {
            let shown = if self.query.is_empty() { String::new() } else { fit_tail(&self.query, 12.5 * u, sb.w - 50.0 * u) };
            draw_rectangle(tx + text_w(&shown, 12.5 * u) + 2.0 * u, sb.y + 7.0 * u, 1.6, sb.h - 14.0 * u, hex(0xffffff, 0.9));
        }
        // ---- ドロップダウンの一覧 (いちばん手前に重ねる)
        if let (Some(ri), Some(_)) = (self.dd, dd0) {
            if let Kind::Dropdown(items) = ROWS[ri].kind {
                let (m, click) = (m_real, click_real);
                let ih = 26.0 * u;
                let b = self.dd_rect;
                let lh = ih * items.len() as f32 + 8.0 * u;
                let below = h - (b.y + b.h) > lh + 8.0 * u;
                let ly = if below { b.y + b.h + 3.0 * u } else { (b.y - lh - 3.0 * u).max(y0 + 4.0 * u) };
                let lw = b.w.max(190.0 * u);
                let lx = (b.x + b.w - lw).max(px + 4.0 * u);
                draw_rectangle(lx + 3.0 * u, ly + 4.0 * u, lw, lh, hex(0x000000, 0.35));
                draw_rectangle(lx, ly, lw, lh, hex(0x120d19, 0.99));
                draw_rectangle_lines(lx, ly, lw, lh, 1.0, hex(NPINK, 0.6));
                let cur = (ROWS[ri].get)(&st);
                let mut picked = None;
                for (i, it) in items.iter().enumerate() {
                    let r2 = Rect::new(lx + 4.0 * u, ly + 4.0 * u + i as f32 * ih, lw - 8.0 * u, ih);
                    let sel = i as i32 == cur;
                    let hot = r2.contains(m);
                    if sel {
                        draw_rectangle(r2.x, r2.y, r2.w, r2.h, hex(NPINK, 0.28));
                        draw_rectangle(r2.x, r2.y, 3.0 * u, r2.h, hex(NPINK, 1.0));
                    } else if hot {
                        draw_rectangle(r2.x, r2.y, r2.w, r2.h, hex(0xffffff, 0.10));
                    }
                    text_l(it, r2.x + 14.0 * u, r2.y + 18.0 * u, 11.5 * u, hex(0xffffff, if sel || hot { 1.0 } else { 0.8 }));
                    if click && hot {
                        picked = Some(i as i32);
                    }
                }
                if let Some(v) = picked {
                    self.apply(ri, v);
                    self.dd = None;
                } else if click && !Rect::new(lx, ly, lw, lh).contains(m) {
                    self.dd = None;
                }
            } else {
                self.dd = None;
            }
        }
        // ---- 音補正の専用メニュー (画面の中央に重ねる)
        if self.offset_open {
            let (m, click) = (m_real, click_real);
            draw_rectangle(0.0, y0, w, h - y0, hex(0x000000, 0.55));
            let (dw, dh) = (460.0 * u, 270.0 * u);
            let (dx, dy) = ((w - dw) * 0.5, (h - dh) * 0.5);
            skew_right(dx, dy, dw, dh, 0.0, hex(0x1d1824, 0.99), hex(0x1d1824, 0.99));
            draw_rectangle(dx, dy, dw, 3.0 * u, hex(NPINK, 1.0));
            text_l("音補正", dx + 22.0 * u, dy + 36.0 * u, 18.0 * u, WHITE);
            text_l("メトロノームに合わせて SPACE (3回以上) → Enter で反映", dx + 22.0 * u, dy + 56.0 * u, 11.0 * u, hex(0xffffff, 0.55));
            let cur = settings::get().offset_ms;
            text_l(&format!("{:+} ms", cur), dx + 22.0 * u, dy + 108.0 * u, 34.0 * u, hex(NPINK, 1.0));
            let oi = ROWS.iter().position(|r| matches!(r.kind, Kind::Offset)).unwrap();
            for (i, (lab, d)) in [("−", -1), ("+", 1), ("0", 0)].iter().enumerate() {
                let r2 = Rect::new(dx + 190.0 * u + i as f32 * 46.0 * u, dy + 82.0 * u, 40.0 * u, 32.0 * u);
                slant(r2.x, r2.y, r2.w, r2.h, 6.0 * u, if r2.contains(m) { hex(0x4a3458, 1.0) } else { hex(0x2a1a33, 1.0) });
                text_c(lab, r2.x + r2.w * 0.5 + 2.0 * u, r2.y + 22.0 * u, 15.0 * u, WHITE);
                if modal && click && r2.contains(m) {
                    let big = if is_key_down(KeyCode::LeftShift) { 10 } else { 1 };
                    self.apply(oi, if *d == 0 { 0 } else { cur + d * big });
                }
            }
            // メトロノームの輪
            let (mx2, my2) = (dx + dw - 56.0 * u, dy + 98.0 * u);
            draw_circle_lines(mx2, my2, 28.0 * u, 2.0, hex(0xffffff, 0.25));
            draw_circle(mx2, my2, 10.0 * u * (1.0 + 0.8 * self.flash), hex(NPINK, 0.5 + 0.5 * self.flash));
            // ずれの分布
            let (bx, by, bw) = (dx + 22.0 * u, dy + 156.0 * u, dw - 110.0 * u);
            text_l("タップ計測", bx, by - 12.0 * u, 12.0 * u, hex(0xffffff, 0.9));
            draw_rectangle(bx, by, bw, 8.0 * u, hex(0xffffff, 0.10));
            draw_rectangle(bx + bw * 0.5 - 1.0, by - 5.0 * u, 2.0, 18.0 * u, hex(0xffffff, 0.6));
            for d in &self.taps {
                draw_circle(bx + bw * (0.5 + 0.5 * (d / 200.0).clamp(-1.0, 1.0)), by + 4.0 * u, 4.5 * u, hex(CYAN, 0.85));
            }
            if self.taps.len() >= 3 {
                let avg = self.taps.iter().sum::<f32>() / self.taps.len() as f32;
                text_l(&format!("{:+.0} ms", avg), bx + bw + 12.0 * u, by + 9.0 * u, 13.0 * u, hex(NYELLOW, 1.0));
            } else {
                text_l(&format!("{} / 3", self.taps.len()), bx + bw + 12.0 * u, by + 9.0 * u, 12.0 * u, hex(0xffffff, 0.5));
            }
            if !self.msg.is_empty() {
                text_l(&self.msg, bx, by + 34.0 * u, 11.5 * u, hex(NMINT, 0.95));
            }
            // 閉じる
            let cr = Rect::new(dx + dw - 122.0 * u, dy + dh - 46.0 * u, 100.0 * u, 30.0 * u);
            slant_grad(cr.x, cr.y, cr.w, cr.h, 8.0 * u, hex(if cr.contains(m) { 0xff8cba } else { NPINK }, 1.0), hex(NVIOLET, 1.0));
            text_c("閉じる", cr.x + cr.w * 0.5 + 3.0 * u, cr.y + 20.0 * u, 12.5 * u, hex(0x2a1330, 1.0));
            text_l("Backspace: 0 に戻す / Shift: 10ms", dx + 22.0 * u, dy + dh - 24.0 * u, 10.0 * u, hex(0xffffff, 0.4));
            if modal && click && (cr.contains(m) || !Rect::new(dx, dy, dw, dh).contains(m)) {
                self.offset_open = false;
                self.taps.clear();
                self.msg.clear();
            }
        }
        if close {
            Some(Go::Title)
        } else {
            None
        }
    }
}
