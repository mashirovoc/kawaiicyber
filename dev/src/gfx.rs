use macroquad::prelude::*;
use std::cell::RefCell;

// kawaiiplayer2 のパレット (ポップちゃん: ピンク / 空色 / ラベンダー)
pub const CYAN: u32 = 0x6ccbf6; // 空色
pub const NPINK: u32 = 0xf783ac; // ピンク
pub const NVIOLET: u32 = 0xb79cff; // ラベンダー
pub const NYELLOW: u32 = 0xffd97a;
pub const NMINT: u32 = 0x7ee8c0;

pub fn hex(c: u32, a: f32) -> Color {
    Color::new(
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
        a,
    )
}

pub fn with_a(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

/// フレームレート非依存の指数スムージング (ぬるぬるの基本)
pub fn damp(cur: f32, target: f32, rate: f32, dt: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-rate * dt).exp())
}

pub fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub fn ease_out_back(x: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

/// ビートに同期した 1→0 のパルス
pub fn pulse(t: f64, bpm: f64) -> f32 {
    let p = (t * bpm / 60.0).fract() as f32;
    (1.0 - p).powi(3)
}

pub fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x & 0xffff) as f32 / 65535.0
}

// ---------------------------------------------------------------- assets

thread_local! {
    static FONTS: RefCell<Vec<Font>> = const { RefCell::new(Vec::new()) };
    static TEXS: RefCell<Vec<Texture2D>> = const { RefCell::new(Vec::new()) };
}

pub const TEX_TACHIE: usize = 0;
pub const TEX_CHIBI: usize = 1;

pub fn init_assets() {
    let rg = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/LINESeedJP_TTF_Rg.ttf")).unwrap();
    let bd = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/LINESeedJP_TTF_Eb.ttf")).unwrap();
    // 0: 通常 / 1: 太字 / 2: 韓国語 / 3: タイ語 / 4: 繁体字の中国語 (LINE Seed の同じ系統)
    let kr = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/LINESeedKR_Rg.ttf")).unwrap();
    let th = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/LINESeedSansTH_Rg.ttf")).unwrap();
    let tw = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/LINESeedTW_Rg.ttf")).unwrap();
    FONTS.with(|f| *f.borrow_mut() = vec![rg, bd, kr, th, tw]);
    let mut texs = Vec::new();
    for bytes in [&include_bytes!("../assets/popchan.png")[..], &include_bytes!("../assets/popchan_chibi.png")[..]] {
        let t = Texture2D::from_file_with_format(bytes, Some(ImageFormat::Png));
        t.set_filter(FilterMode::Linear);
        texs.push(t);
    }
    TEXS.with(|t| *t.borrow_mut() = texs);
}

pub fn tex(i: usize) -> Texture2D {
    TEXS.with(|t| t.borrow()[i].clone())
}

/// 画像を中心基準で描く
pub fn draw_img(i: usize, cx: f32, cy: f32, h: f32, rot: f32, c: Color) {
    let t = tex(i);
    let r = t.width() / t.height();
    let w = h * r;
    draw_texture_ex(
        &t,
        cx - w * 0.5,
        cy - h * 0.5,
        c,
        DrawTextureParams { dest_size: Some(vec2(w, h)), rotation: rot, ..Default::default() },
    );
}

// ---------------------------------------------------------------- text
// 文字は、要求サイズ以上でいちばん近い「描画サイズ」で一度だけ作り (グリフアトラス)、
// 足りない分は縮小して合わせる。引き伸ばすとにじむので、拡大にはしない (約 6% 刻みの細かい段階)
const SIZES: [u16; 58] = [
    12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 28, 30, 32, 34, 36, 38, 40, 42, 45, 48, 51, 54, 57, 60, 64, 68, 72, 76, 80, 85, 90, 95, 100, 106, 112, 118, 125, 132, 140, 148, 156, 165, 175, 185, 196, 208, 220, 233, 247, 262, 278, 295, 312, 330,
];

fn quant(size: f32) -> (u16, f32) {
    let i = SIZES.partition_point(|s| (*s as f32) < size - 0.01);
    let q = SIZES[i.min(SIZES.len() - 1)];
    (q, size / q as f32)
}

fn is_bold(size: f32) -> bool {
    size >= 46.0
}

/// 文字の種類 (ハングル / タイ文字 / かな / 漢字) を調べる
fn scripts(s: &str) -> (bool, bool, bool, bool) {
    let (mut hangul, mut thai, mut kana, mut han) = (false, false, false, false);
    for c in s.chars() {
        match c as u32 {
            0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F => hangul = true,
            0x0E00..=0x0E7F => thai = true,
            0x3040..=0x30FF | 0x31F0..=0x31FF => kana = true,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => han = true,
            _ => {}
        }
    }
    (hangul, thai, kana, han)
}

thread_local! {
    /// true の間、かなのない漢字だけの文字列は、中国語として繁体字のフォントで描く (チャットの本文など)
    static ZH_HINT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// チャットなど、いろいろな言語が来る文字を描くときに true にする (繁体字の中国語を TW フォントで描く)
pub fn set_zh_hint(on: bool) {
    ZH_HINT.with(|z| z.set(on));
}

/// 使うフォントの番号: ハングル → KR / タイ文字 → TH / (ヒント時) かなのない漢字 → TW / それ以外は日本語の通常・太字
fn font_idx(s: &str, size: f32, n: usize) -> usize {
    if n > 4 {
        let (hangul, thai, kana, han) = scripts(s);
        if hangul {
            return 2;
        }
        if thai {
            return 3;
        }
        if han && !kana && ZH_HINT.with(|z| z.get()) {
            return 4;
        }
    }
    is_bold(size) as usize
}

pub fn text_w(s: &str, size: f32) -> f32 {
    let (q, sc) = quant(size);
    FONTS.with(|f| {
        let f = f.borrow();
        measure_text(s, Some(&f[font_idx(s, size, f.len())]), q, sc).width
    })
}

pub fn text_l(s: &str, x: f32, y: f32, size: f32, c: Color) {
    let (q, sc) = quant(size);
    FONTS.with(|f| {
        let f = f.borrow();
        draw_text_ex(
            s,
            x,
            y,
            TextParams { font: Some(&f[font_idx(s, size, f.len())]), font_size: q, font_scale: sc, color: c, ..Default::default() },
        );
    });
}

pub fn text_c(s: &str, cx: f32, y: f32, size: f32, c: Color) {
    text_l(s, cx - text_w(s, size) * 0.5, y, size, c);
}

pub fn text_r(s: &str, rx: f32, y: f32, size: f32, c: Color) {
    text_l(s, rx - text_w(s, size), y, size, c);
}

/// 発光文字 (オフセット重ね描き)
pub fn glow_text_c(s: &str, cx: f32, y: f32, size: f32, c: Color, glow: f32) {
    let g = with_a(c, 0.13 * glow);
    for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-3.5, 3.5), (3.5, -3.5)] {
        text_c(s, cx + dx, y + dy, size, g);
    }
    text_c(s, cx, y, size, c);
}

// ---------------------------------------------------------------- shapes

fn mesh2(pts: &[Vec2], center: Vec2, f: &dyn Fn(f32, f32) -> Color) {
    let mut vs = Vec::with_capacity(pts.len() + 1);
    vs.push(Vertex::new(center.x, center.y, 0.0, 0.0, 0.0, f(center.x, center.y)));
    for p in pts {
        vs.push(Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, f(p.x, p.y)));
    }
    let n = pts.len() as u16;
    let mut idx = Vec::with_capacity(pts.len() * 3);
    for i in 0..n {
        idx.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    draw_mesh(&Mesh { vertices: vs, indices: idx, texture: None });
}

fn rrect_pts(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Vec2> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let corners = [
        (x + w - r, y + r, -90.0f32),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 90.0),
        (x + r, y + r, 180.0),
    ];
    let seg = if r < 2.0 { 1 } else { 7 };
    let mut pts = Vec::new();
    for (cx, cy, a0) in corners {
        for k in 0..=seg {
            let a = (a0 + 90.0 * k as f32 / seg as f32).to_radians();
            pts.push(vec2(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

/// 角丸四角形 (座標から色を決める汎用版。線形グラデーションなら厳密)
pub fn rrect_f(x: f32, y: f32, w: f32, h: f32, r: f32, f: &dyn Fn(f32, f32) -> Color) {
    mesh2(&rrect_pts(x, y, w, h, r), vec2(x + w * 0.5, y + h * 0.5), f);
}

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    rrect_f(x, y, w, h, r, &|_, _| c);
}

pub fn rrect_h(x: f32, y: f32, w: f32, h: f32, r: f32, left: Color, right: Color) {
    rrect_f(x, y, w, h, r, &|px, _| mix(left, right, (px - x) / w));
}

pub fn rrect_line(x: f32, y: f32, w: f32, h: f32, r: f32, th: f32, c: Color) {
    let p = rrect_pts(x, y, w, h, r);
    for i in 0..p.len() {
        let a = p[i];
        let b = p[(i + 1) % p.len()];
        draw_line(a.x, a.y, b.x, b.y, th, c);
    }
}

pub fn grad_rect(x: f32, y: f32, w: f32, h: f32, top: Color, bottom: Color) {
    let v = |px, py, c: Color| Vertex::new(px, py, 0.0, 0.0, 0.0, c);
    draw_mesh(&Mesh {
        vertices: vec![v(x, y, top), v(x + w, y, top), v(x + w, y + h, bottom), v(x, y + h, bottom)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

pub fn grad_rect_h(x: f32, y: f32, w: f32, h: f32, left: Color, right: Color) {
    let v = |px, py, c: Color| Vertex::new(px, py, 0.0, 0.0, 0.0, c);
    draw_mesh(&Mesh {
        vertices: vec![v(x, y, left), v(x + w, y, right), v(x + w, y + h, right), v(x, y + h, left)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

/// 平行四辺形 (osu! のメニューボタン風)。skew>0 で下側が左にずれる
pub fn slant(x: f32, y: f32, w: f32, h: f32, skew: f32, c: Color) {
    slant_grad(x, y, w, h, skew, c, c);
}

pub fn slant_grad(x: f32, y: f32, w: f32, h: f32, skew: f32, l: Color, r: Color) {
    let v = |p: Vec2, c: Color| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c);
    draw_mesh(&Mesh {
        vertices: vec![
            v(vec2(x + skew, y), l),
            v(vec2(x + w, y), r),
            v(vec2(x + w - skew, y + h), r),
            v(vec2(x, y + h), l),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

pub fn slant_outline(x: f32, y: f32, w: f32, h: f32, skew: f32, th: f32, c: Color) {
    let a = vec2(x + skew, y);
    let b = vec2(x + w, y);
    let cc = vec2(x + w - skew, y + h);
    let d = vec2(x, y + h);
    for (p, q) in [(a, b), (b, cc), (cc, d), (d, a)] {
        draw_line(p.x, p.y, q.x, q.y, th, c);
    }
}

pub fn star(cx: f32, cy: f32, r: f32, c: Color) {
    let mut pts = Vec::new();
    for i in 0..10 {
        let rr = if i % 2 == 0 { r } else { r * 0.45 };
        let a = (i as f32 * 36.0 - 90.0).to_radians();
        pts.push(vec2(cx + rr * a.cos(), cy + rr * a.sin()));
    }
    mesh2(&pts, vec2(cx, cy), &|_, _| c);
}

/// 小さなバッジ (角丸ピル)。描いた幅を返す
pub fn badge(s: &str, x: f32, y: f32, size: f32, bg: Color, fg: Color) -> f32 {
    let w = text_w(s, size) + size * 1.1;
    rrect(x, y, w, size * 1.5, size * 0.75, bg);
    text_l(s, x + size * 0.55, y + size * 1.08, size, fg);
    w
}

/// 3D 空間の四角形 (頂点色つき)
pub fn quad3(p: [Vec3; 4], c: [Color; 4]) {
    let vs = (0..4).map(|i| Vertex::new(p[i].x, p[i].y, p[i].z, 0.0, 0.0, c[i])).collect();
    draw_mesh(&Mesh { vertices: vs, indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2], texture: None });
}

// ---------------------------------------------------------------- background

fn glow(cx: f32, cy: f32, r: f32, c: Color) {
    let n = [5, 10, 16][crate::settings::get().quality as usize];
    for k in 0..n {
        let f = k as f32 / n as f32;
        draw_circle(cx, cy, r * (1.0 - f), with_a(c, c.a / n as f32 * 1.6));
    }
}

/// 全画面共通の背景: 暗い梅色 + やわらかい光 + osu! 風の三角形 + うっすらサイバーグリッド
pub fn background(t: f64, beat: f32, tint: Color) {
    let (w, h) = (screen_width(), screen_height());
    let ts = t as f32;
    grad_rect(0.0, 0.0, w, h, hex(0x0c0710, 1.0), hex(0x1a0f22, 1.0));

    // 光の玉 (ゆっくり漂う)
    glow(w * (0.12 + 0.03 * (ts * 0.17).sin()), h * (0.18 + 0.04 * (ts * 0.13).cos()), h * (0.75 + 0.03 * beat), hex(NPINK, 0.20));
    glow(w * (0.88 + 0.03 * (ts * 0.11).cos()), h * (0.85 + 0.03 * (ts * 0.19).sin()), h * (0.8 + 0.03 * beat), hex(CYAN, 0.17));
    glow(w * 0.5, h * 0.5, h * 0.7, with_a(tint, 0.12));

    // サイバーグリッド
    let step = (h / 11.0).max(48.0);
    let off = (ts * 8.0) % step;
    let mut x = -off;
    while x < w {
        draw_line(x, 0.0, x, h, 1.0, hex(CYAN, 0.045));
        x += step;
    }
    let mut y = off;
    while y < h {
        draw_line(0.0, y, w, y, 1.0, hex(CYAN, 0.045));
        y += step;
    }

    // 浮遊する三角形 (osu! のロゴ背景のオマージュ)
    let q = crate::settings::get().quality as usize;
    for i in 0..[8u32, 18, 26][q] {
        let sp = 0.012 + hash(i + 900) * 0.03;
        let py = 1.1 - (hash(i + 100) + ts * sp).rem_euclid(1.2);
        let px = hash(i + 200) * w + (ts * 0.3 + i as f32).sin() * 18.0;
        let r = (18.0 + hash(i + 300) * 70.0) * (h / 720.0);
        let col = [NPINK, CYAN, NVIOLET][(i % 3) as usize];
        let a = 0.05 + 0.08 * hash(i + 400) + 0.04 * beat;
        let rot = ts * (hash(i + 500) - 0.5) * 40.0 + hash(i + 600) * 360.0;
        draw_poly(px, py * h, 3, r, rot, hex(col, a * 0.45));
        draw_poly_lines(px, py * h, 3, r, rot, 1.5, hex(col, a * 1.6));
    }

    // きらきら
    for i in 0..[12u32, 26, 40][q] {
        let x = hash(i * 3) * w;
        let y = hash(i * 3 + 1) * h;
        let tw = ((ts * (0.6 + hash(i * 3 + 2)) + i as f32).sin() * 0.5 + 0.5).powi(3);
        draw_circle(x, y, 1.0 + hash(i) * 1.6, hex(0xffffff, tw * 0.5));
    }

    // ビネット + スキャンライン
    grad_rect_h(0.0, 0.0, w * 0.22, h, hex(0x000000, 0.45), hex(0x000000, 0.0));
    grad_rect_h(w * 0.78, 0.0, w * 0.22, h, hex(0x000000, 0.0), hex(0x000000, 0.45));
    let mut y = 0.0;
    while y < h && q >= 1 {
        draw_rectangle(0.0, y, w, 1.0, hex(0x000000, 0.07));
        y += if q == 2 { 3.0 } else { 5.0 };
    }
}

/// 上部ツールバー (osu! の細い黒帯)
pub fn toolbar(t: f64, label: &str) {
    let w = screen_width();
    let u = screen_height() / 720.0;
    let bh = 34.0 * u;
    grad_rect(0.0, 0.0, w, bh, hex(0x08040c, 0.96), hex(0x120a18, 0.92));
    draw_rectangle(0.0, bh - 1.0, w, 1.0, hex(NPINK, 0.35));
    // 左: 設定 (歯車) とホーム (osu! と同じ並び)。押すと main が受け取る
    let (mx, my) = macroquad::prelude::mouse_position();
    let click = is_mouse_button_pressed(MouseButton::Left);
    let open = OVERLAY_OPEN.load(std::sync::atomic::Ordering::Relaxed);
    for (k, req) in [(0usize, 1u8), (1, 2), (2, 3)] {
        let r = Rect::new(k as f32 * 46.0 * u, 0.0, 46.0 * u, bh - 1.0);
        let hot = r.contains(vec2(mx, my));
        let chat_open = CHAT_OPEN.load(std::sync::atomic::Ordering::Relaxed);
        if (k == 0 && open && !chat_open) || (k == 2 && chat_open) {
            draw_rectangle(r.x, r.y, r.w, r.h, hex(0xe0306a, 1.0));
        } else if hot {
            draw_rectangle(r.x, r.y, r.w, r.h, hex(0xffffff, 0.12));
        }
        let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        if k == 0 {
            icon_gear(cx, cy, 8.5 * u, WHITE);
        } else if k == 1 {
            icon_home(cx, cy, 8.5 * u, WHITE);
        } else {
            icon_chat(cx, cy - 1.0 * u, 7.5 * u, WHITE);
            let n = CHAT_UNREAD.load(std::sync::atomic::Ordering::Relaxed);
            if n > 0 {
                draw_circle(cx + 9.0 * u, cy - 8.0 * u, 6.5 * u, hex(0xff5d73, 1.0));
                text_c(&n.min(99).to_string(), cx + 9.0 * u, cy - 5.0 * u, 8.5 * u, WHITE);
            }
        }
        if hot && click {
            TB_REQ.store(req, std::sync::atomic::Ordering::Relaxed);
        }
    }
    text_l(label, 152.0 * u, 23.0 * u, 16.0 * u, hex(0xffffff, 0.9));

    let (cl, al) = toolbar_layout(w, u);
    // 時計: アイコン (本物の時刻の針) + 現在時刻 + 起動してからの時間 (osu! の running 表示)
    let (hh, mm, ss) = local_time();
    let (cx, cy, r) = (cl + 11.0 * u, 17.0 * u, 10.0 * u);
    draw_circle_lines(cx, cy, r, 1.8, hex(0xffffff, 0.9));
    let tau = std::f32::consts::TAU;
    let ha = ((hh % 12) as f32 + mm as f32 / 60.0) / 12.0 * tau - std::f32::consts::FRAC_PI_2;
    let ma = (mm as f32 + ss as f32 / 60.0) / 60.0 * tau - std::f32::consts::FRAC_PI_2;
    draw_line(cx, cy, cx + ha.cos() * r * 0.55, cy + ha.sin() * r * 0.55, 1.8, hex(0xffffff, 0.95));
    draw_line(cx, cy, cx + ma.cos() * r * 0.85, cy + ma.sin() * r * 0.85, 1.4, hex(NPINK, 1.0));
    text_l(&format!("{:02}:{:02}:{:02}", hh, mm, ss), cl + 28.0 * u, 18.0 * u, 16.0 * u, hex(0xffffff, 0.95));
    let run = t as u64;
    text_l(&format!("running {:02}:{:02}:{:02}", run / 3600, (run / 60) % 60, run % 60), cl + 28.0 * u, 30.0 * u, 9.0 * u, hex(NPINK, 1.0));

    // アカウント: 名前 + アイコン (ログインは未実装なので Guest)
    let name_w = text_w("Guest", 16.0 * u);
    // ボイスチャット接続中: アカウントの左に、ミュート / スピーカーミュート / 退出
    let vs = VC_STATE.load(std::sync::atomic::Ordering::Relaxed);
    if vs & 1 != 0 {
        let bw = 30.0 * u;
        let mut bx = al - 14.0 * u - bw * 3.0 - 6.0 * u;
        for k in 0..3u8 {
            let r = Rect::new(bx, 4.0 * u, bw, 26.0 * u);
            let hot = r.contains(vec2(mx, my));
            let off = (k == 0 && vs & 2 != 0) || (k == 1 && vs & 4 != 0);
            let bg = if k == 2 { if hot { hex(0xff5d73, 0.55) } else { hex(0xff5d73, 0.28) } } else if off { hex(0xff5d73, 0.25) } else if hot { hex(0xffffff, 0.16) } else { hex(0xffffff, 0.07) };
            rrect(r.x, r.y, r.w, r.h, 5.0 * u, bg);
            let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            match k {
                0 => crate::chat::mic_icon(cx, cy, 6.0 * u, WHITE, off),
                1 => crate::chat::headphone_icon(cx, cy, 6.0 * u, WHITE, off),
                _ => {
                    // 退出: 扉の枠 + 外へ向かう矢印
                    let w = 1.8;
                    draw_line(cx - 1.0 * u, cy - 7.0 * u, cx - 7.0 * u, cy - 7.0 * u, w, WHITE);
                    draw_line(cx - 7.0 * u, cy - 7.0 * u, cx - 7.0 * u, cy + 7.0 * u, w, WHITE);
                    draw_line(cx - 7.0 * u, cy + 7.0 * u, cx - 1.0 * u, cy + 7.0 * u, w, WHITE);
                    draw_line(cx - 3.0 * u, cy, cx + 7.0 * u, cy, w, WHITE);
                    draw_line(cx + 7.0 * u, cy, cx + 3.5 * u, cy - 3.5 * u, w, WHITE);
                    draw_line(cx + 7.0 * u, cy, cx + 3.5 * u, cy + 3.5 * u, w, WHITE);
                }
            }
            if hot && click {
                VC_REQ.store(k + 1, std::sync::atomic::Ordering::Relaxed);
            }
            bx += bw + 3.0 * u;
        }
    }
    text_l("Guest", al, 23.0 * u, 16.0 * u, hex(0xffffff, 0.95));
    let (ax, ay, asz) = (al + name_w + 8.0 * u, 4.0 * u, 26.0 * u);
    rrect_tex(&tex(TEX_CHIBI), ax, ay, asz, asz, 5.0 * u, (0.25, 0.09, 0.75, 0.59), WHITE);
    rrect_line(ax, ay, asz, asz, 5.0 * u, 1.5, hex(0xffffff, 0.55));
}

/// 現在の現地時刻 (時, 分, 秒)
pub fn local_time() -> (u32, u32, u32) {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    (st.wHour as u32, st.wMinute as u32, st.wSecond as u32)
}

/// ツールバー右側の配置: (時計ブロックの左端, アカウントブロックの左端)。音楽ボタンはさらに左に置く
pub fn toolbar_layout(w: f32, u: f32) -> (f32, f32) {
    let time_w = text_w("00:00:00", 16.0 * u).max(text_w("running 00:00:00", 9.0 * u));
    let clock_left = w - 18.0 * u - (28.0 * u + time_w);
    let name_w = text_w("Guest", 16.0 * u);
    let account_left = clock_left - 22.0 * u - (name_w + 8.0 * u + 26.0 * u);
    (clock_left, account_left)
}

/// 角丸の中に、テクスチャの一部 (uv 範囲) を描く。アバターなど
pub fn rrect_tex(tex: &Texture2D, x: f32, y: f32, w: f32, h: f32, r: f32, uv: (f32, f32, f32, f32), c: Color) {
    let (u0, v0, u1, v1) = uv;
    let pts = rrect_pts(x, y, w, h, r);
    let map = |px: f32, py: f32| (u0 + (px - x) / w * (u1 - u0), v0 + (py - y) / h * (v1 - v0));
    let (cu, cv) = map(x + w * 0.5, y + h * 0.5);
    let mut vs = vec![Vertex::new(x + w * 0.5, y + h * 0.5, 0.0, cu, cv, c)];
    for p in &pts {
        let (pu, pv) = map(p.x, p.y);
        vs.push(Vertex::new(p.x, p.y, 0.0, pu, pv, c));
    }
    let n = pts.len() as u16;
    let mut idx = Vec::new();
    for i in 0..n {
        idx.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    draw_mesh(&Mesh { vertices: vs, indices: idx, texture: Some(tex.clone()) });
}

// ---------------------------------------------------------------- cover images

/// テクスチャを (x,y,w,h) いっぱいに、縦横比を保って中央トリミングで描く (UV 範囲を返す)
pub fn cover_uv(tex: &Texture2D, w: f32, h: f32) -> (f32, f32, f32, f32) {
    let ta = tex.width() / tex.height();
    let ra = w / h;
    if ta > ra {
        let k = ra / ta;
        ((1.0 - k) * 0.5, 0.0, (1.0 + k) * 0.5, 1.0)
    } else {
        let k = ta / ra;
        (0.0, (1.0 - k) * 0.5, 1.0, (1.0 + k) * 0.5)
    }
}

pub fn draw_cover(tex: &Texture2D, x: f32, y: f32, w: f32, h: f32, tint: Color) {
    let (u0, v0, u1, v1) = cover_uv(tex, w, h);
    draw_texture_ex(
        tex,
        x,
        y,
        tint,
        DrawTextureParams { dest_size: Some(vec2(w, h)), source: Some(Rect::new(u0 * tex.width(), v0 * tex.height(), (u1 - u0) * tex.width(), (v1 - v0) * tex.height())), ..Default::default() },
    );
}

/// テクスチャ付きの 3D 四角形 (両面)。uv は各頂点の (u, v)
pub fn quad3_tex(p: [Vec3; 4], uv: [(f32, f32); 4], tex: &Texture2D, c: Color) {
    let vs = (0..4).map(|i| Vertex::new(p[i].x, p[i].y, p[i].z, uv[i].0, uv[i].1, c)).collect();
    draw_mesh(&Mesh { vertices: vs, indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2], texture: Some(tex.clone()) });
}

// ---------------------------------------------------------------- 長い文字の短縮

/// 幅 maxw に収まるように、末尾を … で省略する
pub fn fit_text(s: &str, size: f32, maxw: f32) -> String {
    if text_w(s, size) <= maxw {
        return s.to_string();
    }
    let mut out: Vec<char> = s.chars().collect();
    while !out.is_empty() {
        out.pop();
        let cand: String = out.iter().collect::<String>() + "…";
        if text_w(&cand, size) <= maxw {
            return cand;
        }
    }
    "…".to_string()
}

/// 幅 maxw に収まるように、先頭を … で省略する (入力中、打っている末尾を見せたいとき)
pub fn fit_tail(s: &str, size: f32, maxw: f32) -> String {
    if text_w(s, size) <= maxw {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    for start in 1..chars.len() {
        let cand = format!("…{}", chars[start..].iter().collect::<String>());
        if text_w(&cand, size) <= maxw {
            return cand;
        }
    }
    "…".to_string()
}

/// 枠 (幅 maxw) に収める文字描画: まず文字を最大 25% まで小さくし、それでも入らなければ … で省略する
pub fn text_fit_l(s: &str, x: f32, y: f32, size: f32, maxw: f32, c: Color) {
    let mut sz = size;
    while sz > size * 0.75 && text_w(s, sz) > maxw {
        sz -= size * 0.05;
    }
    text_l(&fit_text(s, sz, maxw), x, y, sz, c);
}

// ---------------------------------------------------------------- ローディング画面

/// かわいいローディング画面 (黒い画面の代わり)。
/// veil: 背景のうめ色の濃さ (0〜1)。content: ポップちゃんと文字の濃さ (0〜1)。
/// 重い処理の前に 1 フレームだけ描いて見せるほか、画面遷移のフェードにも使う
pub fn draw_loading(msg: &str, veil: f32, content: f32) {
    let (w, h) = (screen_width(), screen_height());
    let u = h / 720.0;
    let t = get_time() as f32;
    grad_rect(0.0, 0.0, w, h, hex(0x150b20, veil), hex(0x07030d, veil));
    if content <= 0.01 {
        return;
    }
    let a = content;
    // ぴょんぴょん跳ねるポップちゃん (影つき)
    let phase = (t * 3.2).sin().abs();
    let hop = phase * 22.0 * u;
    let cx = w * 0.5;
    let cy = h * 0.44;
    draw_ellipse(cx, cy + h * 0.155, (82.0 - 20.0 * phase) * u, (16.0 - 4.0 * phase) * u, 0.0, hex(0x000000, 0.35 * a));
    draw_img(TEX_CHIBI, cx, cy - hop, h * 0.34, (t * 3.2).sin() * 0.05, hex(0xffffff, a));
    // メッセージ (末尾の「…」は動く点)
    let ty = h * 0.72;
    text_c(msg, cx, ty, 28.0 * u, hex(0xffffff, a));
    let dots = ".".repeat(((t * 2.5) as usize) % 4);
    text_l(&dots, cx + text_w(msg, 28.0 * u) * 0.5 + 4.0 * u, ty, 28.0 * u, hex(NPINK, a));
    // ハートが順番に跳ねる
    for i in 0..3 {
        let p = ((t * 2.4 - i as f32 * 0.35).sin() * 0.5 + 0.5).powi(2);
        let col = [NPINK, CYAN, NVIOLET][i];
        text_c("♥", cx + (i as f32 - 1.0) * 34.0 * u, ty + 46.0 * u - p * 14.0 * u, 26.0 * u, hex(col, a * (0.5 + 0.5 * p)));
    }
}

// ---------------------------------------------------------------- mouse (ポップアップの下の要素を反応させない)
static MOUSE_BLOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 音楽パネルなどの上にカーソルがある間は true。各画面のマウス入力はこの下のラッパーを通す
pub fn set_mouse_block(b: bool) {
    MOUSE_BLOCK.store(b, std::sync::atomic::Ordering::Relaxed);
}
fn blocked() -> bool {
    MOUSE_BLOCK.load(std::sync::atomic::Ordering::Relaxed)
}
pub mod ui {
    use macroquad::prelude::*;
    pub fn mouse_position() -> (f32, f32) {
        if super::blocked() { (-9999.0, -9999.0) } else { macroquad::prelude::mouse_position() }
    }
    pub fn mouse_delta_position() -> Vec2 {
        if super::blocked() { Vec2::ZERO } else { macroquad::prelude::mouse_delta_position() }
    }
    pub fn is_mouse_button_pressed(b: MouseButton) -> bool {
        !super::blocked() && macroquad::prelude::is_mouse_button_pressed(b)
    }
    pub fn is_mouse_button_down(b: MouseButton) -> bool {
        !super::blocked() && macroquad::prelude::is_mouse_button_down(b)
    }
    pub fn mouse_wheel() -> (f32, f32) {
        if super::blocked() { (0.0, 0.0) } else { macroquad::prelude::mouse_wheel() }
    }
}

/// text_fit_l の中央寄せ版 (x が中心)
pub fn text_fit_c(s: &str, x: f32, y: f32, size: f32, maxw: f32, c: Color) {
    let mut sz = size;
    while sz > size * 0.75 && text_w(s, sz) > maxw {
        sz -= size * 0.05;
    }
    text_c(&fit_text(s, sz, maxw), x, y, sz, c);
}

// ---------------------------------------------------------------- 斜めのデザイン (osu! 風) とアイコン

/// 斜めの帯の外周の点 (上辺: 左→右、下辺: 右→左)。色のグラデーションのため辺を細かく割る
fn slant_ring(x: f32, y: f32, w: f32, h: f32, skew: f32) -> Vec<Vec2> {
    let n = 12;
    let mut v = Vec::new();
    for i in 0..=n {
        let f = i as f32 / n as f32;
        v.push(vec2(x + skew + (w - skew) * f, y));
    }
    for i in 0..=n {
        let f = 1.0 - i as f32 / n as f32;
        v.push(vec2(x + (w - skew) * f, y + h));
    }
    v
}

/// 斜めの帯に、カバー画像を描く。f(x,y) は頂点ごとの色
pub fn slant_cover(tex: &Texture2D, x: f32, y: f32, w: f32, h: f32, skew: f32, f: &dyn Fn(f32, f32) -> Color) {
    let (u0, v0, u1, v1) = cover_uv(tex, w, h);
    let uv = |px: f32, py: f32| (u0 + ((px - x) / w).clamp(0.0, 1.0) * (u1 - u0), v0 + ((py - y) / h).clamp(0.0, 1.0) * (v1 - v0));
    let pts = slant_ring(x, y, w, h, skew);
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    let (cu, cv) = uv(cx, cy);
    let mut vs = vec![Vertex::new(cx, cy, 0.0, cu, cv, f(cx, cy))];
    for p in &pts {
        let (pu, pv) = uv(p.x, p.y);
        vs.push(Vertex::new(p.x, p.y, 0.0, pu, pv, f(p.x, p.y)));
    }
    let n = pts.len() as u16;
    let mut idx = Vec::new();
    for i in 0..n {
        idx.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    draw_mesh(&Mesh { vertices: vs, indices: idx, texture: Some(tex.clone()) });
}

/// 右側だけが斜めの板 (情報パネル): 左上 (x,y) から幅 w、下の辺は右が skew だけ短い
pub fn skew_right(x: f32, y: f32, w: f32, h: f32, skew: f32, l: Color, r: Color) {
    let v = |p: Vec2, c: Color| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c);
    draw_mesh(&Mesh {
        vertices: vec![v(vec2(x, y), l), v(vec2(x + w, y), r), v(vec2(x + w - skew, y + h), r), v(vec2(x, y + h), l)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

pub fn icon_play(cx: f32, cy: f32, s: f32, c: Color) {
    draw_triangle(vec2(cx - s * 0.5, cy - s * 0.65), vec2(cx - s * 0.5, cy + s * 0.65), vec2(cx + s * 0.7, cy), c);
}

pub fn icon_back(cx: f32, cy: f32, s: f32, c: Color) {
    draw_line(cx + s * 0.35, cy - s * 0.7, cx - s * 0.35, cy, 2.6, c);
    draw_line(cx - s * 0.35, cy, cx + s * 0.35, cy + s * 0.7, 2.6, c);
}

pub fn icon_plus(cx: f32, cy: f32, s: f32, c: Color) {
    draw_line(cx - s * 0.6, cy, cx + s * 0.6, cy, 2.4, c);
    draw_line(cx, cy - s * 0.6, cx, cy + s * 0.6, 2.4, c);
}

pub fn icon_shuffle(cx: f32, cy: f32, s: f32, c: Color) {
    let (a, b) = (s * 0.7, s * 0.4);
    draw_line(cx - a, cy - b, cx + a * 0.8, cy + b, 2.2, c);
    draw_line(cx - a, cy + b, cx + a * 0.8, cy - b, 2.2, c);
    draw_triangle(vec2(cx + a * 1.15, cy + b), vec2(cx + a * 0.55, cy + b - s * 0.3), vec2(cx + a * 0.55, cy + b + s * 0.3), c);
    draw_triangle(vec2(cx + a * 1.15, cy - b), vec2(cx + a * 0.55, cy - b - s * 0.3), vec2(cx + a * 0.55, cy - b + s * 0.3), c);
}

pub fn icon_gear(cx: f32, cy: f32, s: f32, c: Color) {
    draw_circle_lines(cx, cy, s * 0.42, 2.4, c);
    for k in 0..8 {
        let a = k as f32 / 8.0 * std::f32::consts::TAU;
        draw_line(cx + a.cos() * s * 0.5, cy + a.sin() * s * 0.5, cx + a.cos() * s * 0.78, cy + a.sin() * s * 0.78, 3.0, c);
    }
}

pub fn icon_list(cx: f32, cy: f32, s: f32, c: Color) {
    for k in -1..=1 {
        draw_line(cx - s * 0.7, cy + k as f32 * s * 0.45, cx + s * 0.7, cy + k as f32 * s * 0.45, 2.4, c);
    }
}

pub fn icon_home(cx: f32, cy: f32, s: f32, c: Color) {
    draw_triangle(vec2(cx - s * 0.95, cy - s * 0.1), vec2(cx + s * 0.95, cy - s * 0.1), vec2(cx, cy - s * 0.95), c);
    draw_rectangle(cx - s * 0.65, cy - s * 0.1, s * 1.3, s * 0.95, c);
    draw_rectangle(cx - s * 0.2, cy + s * 0.25, s * 0.4, s * 0.6, hex(0x15101c, 1.0));
}

// ---------------------------------------------------------------- 設定サイドバー用の共有状態
/// ツールバーのボタンの要求 (0=なし 1=設定 2=ホーム)。main が毎フレーム受け取る
/// ボイス接続の状態 (1: 接続中, 2: マイクミュート, 4: スピーカーミュート) と、ツールバーからの要求 (1: ミュート, 2: スピーカー, 3: 退出)
pub static VC_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub static VC_REQ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// ボイス接続中にツールバーへ足すボタン分の幅
pub fn vc_width(u: f32) -> f32 {
    if VC_STATE.load(std::sync::atomic::Ordering::Relaxed) & 1 != 0 { 3.0 * 30.0 * u + 6.0 * 3.0 * u + 14.0 * u } else { 0.0 }
}
pub static TB_REQ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// 設定サイドバーが開いているか (ツールバーの歯車の色用)
pub static OVERLAY_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static KEY_BLOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// サイドバーが開いている間、背面の画面がキー入力を受け取らないようにする
pub fn set_key_block(b: bool) {
    KEY_BLOCK.store(b, std::sync::atomic::Ordering::Relaxed);
}
pub mod keys {
    use macroquad::prelude::*;
    fn blocked() -> bool {
        super::KEY_BLOCK.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn is_key_pressed(k: KeyCode) -> bool {
        !blocked() && macroquad::prelude::is_key_pressed(k)
    }
    pub fn is_key_down(k: KeyCode) -> bool {
        !blocked() && macroquad::prelude::is_key_down(k)
    }
    pub fn get_char_pressed() -> Option<char> {
        if blocked() { None } else { macroquad::prelude::get_char_pressed() }
    }
}

/// 文字入力中の欄の位置を OS に伝える (日本語入力の変換候補の窓が、欄の近くに出る)
pub fn ime_at(x: f32, y: f32) {
    if let Ok(mut p) = crate::display::IME_POS.lock() {
        *p = (x, y, macroquad::prelude::get_time());
    }
    let k = macroquad::miniquad::window::dpi_scale();
    macroquad::miniquad::window::set_ime_position((x * k) as i32, (y * k) as i32);
}

/// 書き出し: トレイから上向きの矢印
pub fn icon_export(cx: f32, cy: f32, s: f32, c: Color) {
    draw_line(cx, cy + s * 0.35, cx, cy - s * 0.75, 2.2, c);
    draw_triangle(vec2(cx, cy - s * 0.95), vec2(cx - s * 0.5, cy - s * 0.35), vec2(cx + s * 0.5, cy - s * 0.35), c);
    draw_line(cx - s * 0.7, cy + s * 0.25, cx - s * 0.7, cy + s * 0.8, 2.0, c);
    draw_line(cx + s * 0.7, cy + s * 0.25, cx + s * 0.7, cy + s * 0.8, 2.0, c);
    draw_line(cx - s * 0.7, cy + s * 0.8, cx + s * 0.7, cy + s * 0.8, 2.0, c);
}

/// 吹き出し (チャット)
pub fn icon_chat(cx: f32, cy: f32, s: f32, c: Color) {
    rrect(cx - s, cy - s * 0.8, s * 2.0, s * 1.4, s * 0.35, c);
    draw_triangle(vec2(cx - s * 0.5, cy + s * 0.5), vec2(cx - s * 0.1, cy + s * 0.5), vec2(cx - s * 0.7, cy + s * 1.0), c);
}

/// チャットの未読数 (ツールバーの吹き出しに出す)
pub static CHAT_UNREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// チャットのパネルが開いているか (ツールバーの表示用)
pub static CHAT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 取り込み: 下向きの矢印がトレイに入る
pub fn icon_import(cx: f32, cy: f32, s: f32, c: Color) {
    draw_line(cx, cy - s * 0.85, cx, cy + s * 0.25, 2.2, c);
    draw_triangle(vec2(cx, cy + s * 0.55), vec2(cx - s * 0.5, cy - s * 0.1), vec2(cx + s * 0.5, cy - s * 0.1), c);
    draw_line(cx - s * 0.7, cy + s * 0.35, cx - s * 0.7, cy + s * 0.85, 2.0, c);
    draw_line(cx + s * 0.7, cy + s * 0.35, cx + s * 0.7, cy + s * 0.85, 2.0, c);
    draw_line(cx - s * 0.7, cy + s * 0.85, cx + s * 0.7, cy + s * 0.85, 2.0, c);
}

/// ごみ箱
pub fn icon_trash(cx: f32, cy: f32, s: f32, c: Color) {
    draw_line(cx - s * 0.8, cy - s * 0.55, cx + s * 0.8, cy - s * 0.55, 2.2, c);
    draw_line(cx - s * 0.3, cy - s * 0.55, cx - s * 0.3, cy - s * 0.85, 2.0, c);
    draw_line(cx + s * 0.3, cy - s * 0.55, cx + s * 0.3, cy - s * 0.85, 2.0, c);
    draw_line(cx - s * 0.3, cy - s * 0.85, cx + s * 0.3, cy - s * 0.85, 2.0, c);
    draw_line(cx - s * 0.6, cy - s * 0.4, cx - s * 0.5, cy + s * 0.85, 2.0, c);
    draw_line(cx + s * 0.6, cy - s * 0.4, cx + s * 0.5, cy + s * 0.85, 2.0, c);
    draw_line(cx - s * 0.5, cy + s * 0.85, cx + s * 0.5, cy + s * 0.85, 2.0, c);
    draw_line(cx - s * 0.18, cy - s * 0.2, cx - s * 0.18, cy + s * 0.6, 1.6, c);
    draw_line(cx + s * 0.18, cy - s * 0.2, cx + s * 0.18, cy + s * 0.6, 1.6, c);
}

