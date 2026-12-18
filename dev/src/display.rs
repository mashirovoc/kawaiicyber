//! 表示方式の切り替え: ウィンドウ / ボーダーレス / 全画面。
//! miniquad の set_fullscreen は次のフレームに遅れて実行されるので、先にそれを切り替え、
//! 数フレーム待ってから Win32 でウィンドウのスタイルと位置を当てる (tick を毎フレーム呼ぶ)。
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::*;

struct State {
    target: Option<u8>,
    wait: u8,
    /// miniquad 側が全画面になっているか
    mq_fullscreen: bool,
    /// ウィンドウ表示のときの位置・大きさ (戻すとき用)
    saved: Option<RECT>,
}

static ST: Mutex<State> = Mutex::new(State { target: None, wait: 0, mq_fullscreen: false, saved: None });

fn hwnd() -> Option<HWND> {
    unsafe { FindWindowW(None, w!("KAWAII//CYBER")).ok() }
}

/// 表示方式を変える (反映は tick で数フレームかけて行う)。mode: 0=ウィンドウ 1=ボーダーレス 2=全画面
pub fn apply(mode: u8) {
    let mut st = ST.lock().unwrap();
    // いまウィンドウ表示なら、戻すときのために位置を覚えておく
    if st.saved.is_none() && !st.mq_fullscreen && mode != 0 {
        if let Some(h) = hwnd() {
            unsafe {
                if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 != 0 {
                    let mut r = RECT::default();
                    if GetWindowRect(h, &mut r).is_ok() {
                        st.saved = Some(r);
                    }
                }
            }
        }
    }
    st.target = Some(mode);
}

/// 毎フレーム呼ぶ
pub fn tick() {
    let mut st = ST.lock().unwrap();
    let Some(mode) = st.target else { return };
    if st.mq_fullscreen != (mode == 2) {
        macroquad::window::set_fullscreen(mode == 2);
        st.mq_fullscreen = mode == 2;
        // IME に「窓が変わった」と知らせ直す (全画面の切り替えのあと、OS の変換窓を出す・出さないを反映させる)
        macroquad::miniquad::window::show_keyboard(true);
        st.wait = 4;
        return;
    }
    if st.wait > 0 {
        st.wait -= 1;
        return;
    }
    st.target = None;
    if mode == 2 {
        return;
    }
    let Some(h) = hwnd() else { return };
    unsafe {
        if mode == 1 {
            let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                let r = mi.rcMonitor;
                let (mw, mh) = (r.right - r.left, r.bottom - r.top);
                // 解像度が選ばれていれば、その大きさの枠なしウィンドウを画面の中央に置く (画面より大きいときは画面いっぱい)
                let (rw, rh) = match RESOLUTIONS.get(crate::settings::get().resolution as usize) {
                    Some(&(w, h)) if w > 0 => ((w as i32).min(mw), (h as i32).min(mh)),
                    _ => (mw, mh),
                };
                let _ = SetWindowPos(h, Some(HWND_TOP), r.left + (mw - rw) / 2, r.top + (mh - rh) / 2, rw, rh, SWP_FRAMECHANGED | SWP_SHOWWINDOW);
            }
        } else {
            SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
            let r = st.saved.take().unwrap_or(RECT { left: 100, top: 100, right: 1380, bottom: 820 });
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_SHOWWINDOW);
        }
    }
}

/// ファイル選択ダイアログなど、別ウィンドウを出す間だけ、ゲームのウィンドウを最小化する。
/// ボーダーレス / 全画面だと、ダイアログがゲームの後ろに隠れて操作できなくなるため。
/// ウィンドウ表示のときは何もしない
pub fn with_window_out_of_the_way<R>(f: impl FnOnce() -> R) -> R {
    let fullish = crate::settings::get().display != 0;
    let h = if fullish { hwnd() } else { None };
    if let Some(h) = h {
        unsafe {
            let _ = ShowWindow(h, SW_MINIMIZE);
        }
    }
    let r = f();
    if let Some(h) = h {
        unsafe {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
    }
    r
}

/// このゲームのウィンドウが前面 (フォーカスあり) か
pub fn is_focused() -> bool {
    match hwnd() {
        Some(h) => unsafe { GetForegroundWindow() == h },
        None => true,
    }
}

/// ウィンドウ表示のときに選べる解像度 (0 = いまのまま)
pub const RESOLUTIONS: [(u32, u32); 11] = [(0, 0), (1280, 720), (1366, 768), (1600, 900), (1920, 1080), (1920, 1200), (2560, 1080), (2560, 1440), (3440, 1440), (3840, 1600), (3840, 2160)];

/// FPS の上限の選択肢 (0 = 制限なし)
pub const FPS_CAPS: [u32; 6] = [0, 30, 60, 120, 144, 240];

/// 解像度を適用する。ウィンドウ: 大きさを変える / ボーダーレス: 画面の中央にその大きさの枠なしウィンドウ / 全画面: 画面いっぱいのまま
pub fn apply_resolution(idx: u8) {
    let Some(&(w, h)) = RESOLUTIONS.get(idx as usize) else { return };
    match crate::settings::get().display {
        1 => {
            ST.lock().unwrap().target = Some(1);
            return;
        }
        0 if w > 0 => {}
        _ => return,
    }
    macroquad::window::request_new_screen_size(w as f32, h as f32);
}


// ---------------------------------------------------------------------------------------------
// 日本語入力 (IME)
//
// 1. 変換中のキーを、ゲームに渡さない。
//    IME が使ったキー (変換中の Enter・Space・矢印・文字キー) は、Windows から VK_PROCESSKEY (0xE5) として届く。
//    miniquad はこれを物理キー (Enter など) の押下として扱ってしまうので、変換の確定で曲が始まったりしていた。
//    変換中と、変換が終わった直後 (150ms) の Enter / Space / 矢印などは、IME にだけ渡して、ゲームのキー入力にしない。
// 2. 全画面では、IME の変換候補の窓が出ない (OS の窓が、全画面のゲームの後ろに隠れる)。
//    そこで、OS の窓を出さないようにして、変換中の文字と候補を、ゲームの画面に自分で描く (draw_ime_overlay)。
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmGetContext(hwnd: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn ImmReleaseContext(hwnd: *mut std::ffi::c_void, himc: *mut std::ffi::c_void) -> i32;
    fn ImmGetCompositionStringW(himc: *mut std::ffi::c_void, index: u32, buf: *mut std::ffi::c_void, len: u32) -> i32;
    fn ImmGetCandidateListW(himc: *mut std::ffi::c_void, index: u32, list: *mut std::ffi::c_void, len: u32) -> u32;
}

static ORIG_PROC: AtomicIsize = AtomicIsize::new(0);
static COMPOSING: AtomicBool = AtomicBool::new(false);
/// この時刻 (ms) まで、変換の直後として扱う
static IME_UNTIL: AtomicU64 = AtomicU64::new(0);

#[derive(Default, Clone)]
pub struct ImeView {
    /// 変換中の文字
    pub comp: String,
    /// 変換候補 (いまのページ) と、その中で選ばれている番号
    pub cands: Vec<String>,
    pub sel: usize,
}
static IME: Mutex<ImeView> = Mutex::new(ImeView { comp: String::new(), cands: Vec::new(), sel: 0 });

fn now_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

fn read_wide(buf: &[u8]) -> String {
    let w: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&w)
}

fn read_composition(h: HWND) -> String {
    const GCS_COMPSTR: u32 = 0x0008;
    unsafe {
        let himc = ImmGetContext(h.0);
        if himc.is_null() {
            return String::new();
        }
        let len = ImmGetCompositionStringW(himc, GCS_COMPSTR, std::ptr::null_mut(), 0);
        let mut s = String::new();
        if len > 0 {
            let mut buf = vec![0u8; len as usize];
            ImmGetCompositionStringW(himc, GCS_COMPSTR, buf.as_mut_ptr() as *mut _, len as u32);
            s = read_wide(&buf);
        }
        ImmReleaseContext(h.0, himc);
        s
    }
}

fn read_candidates(h: HWND) {
    unsafe {
        let himc = ImmGetContext(h.0);
        if himc.is_null() {
            return;
        }
        let size = ImmGetCandidateListW(himc, 0, std::ptr::null_mut(), 0);
        if size >= 24 {
            let mut buf = vec![0u8; size as usize];
            ImmGetCandidateListW(himc, 0, buf.as_mut_ptr() as *mut _, size);
            // CANDIDATELIST: dwSize, dwStyle, dwCount, dwSelection, dwPageStart, dwPageSize, dwOffset[]
            let rd = |i: usize| u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]) as usize;
            let (count, sel, start, page) = (rd(2), rd(3), rd(4), rd(5));
            let page = if page == 0 { 9 } else { page };
            let mut cands = Vec::new();
            for i in start..(start + page).min(count) {
                let Some(off) = (if 24 + i * 4 + 4 <= buf.len() { Some(rd(6 + i)) } else { None }) else { break };
                if off >= buf.len() {
                    break;
                }
                let mut end = off;
                while end + 1 < buf.len() && !(buf[end] == 0 && buf[end + 1] == 0) {
                    end += 2;
                }
                cands.push(read_wide(&buf[off..end]));
            }
            ime_log(format!("候補 {} 件: {:?} 選択 {}", cands.len(), cands, sel));
            if let Ok(mut v) = IME.lock() {
                v.cands = cands;
                v.sel = sel.saturating_sub(start);
            }
        }
        ImmReleaseContext(h.0, himc);
    }
}

/// 日本語入力の動きの記録 (%APPDATA%kawaiicyberime.log。最初の 300 行だけ)。変換候補が出ないときの原因調べ用
fn ime_log(line: String) {
    static N: AtomicU64 = AtomicU64::new(0);
    if N.fetch_add(1, Ordering::Relaxed) >= 300 {
        return;
    }
    if let Ok(a) = std::env::var("APPDATA") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(&a).join("kawaiicyber").join("ime.log")) {
            let _ = writeln!(f, "{} {}", now_ms(), line);
        }
    }
}

unsafe extern "system" fn ime_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    const VK_PROCESSKEY: usize = 0xE5;
    const VK_RETURN: usize = 0x0D;
    const VK_ESCAPE: usize = 0x1B;
    const VK_SPACE: usize = 0x20;
    const VK_TAB: usize = 0x09;
    const GCS_COMPSTR_FLAG: isize = 0x0008;
    const IMN_CLOSECANDIDATE: usize = 0x0004;
    const IMN_CHANGECANDIDATE: usize = 0x0003;
    const IMN_OPENCANDIDATE: usize = 0x0005;
    let key_msg = matches!(msg, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP);
    if key_msg {
        let ime_busy = COMPOSING.load(Ordering::Relaxed) || now_ms() < IME_UNTIL.load(Ordering::Relaxed);
        let guarded = matches!(wp.0, VK_RETURN | VK_ESCAPE | VK_SPACE | VK_TAB | 0x25..=0x28);
        if wp.0 == VK_PROCESSKEY || (ime_busy && guarded) {
            return unsafe { DefWindowProcW(h, msg, wp, lp) };
        }
    }
    if matches!(msg, 0x010D | 0x010E | 0x010F | 0x0281 | 0x0282) {
        ime_log(format!("msg {:#06x} wp {:#x} lp {:#x} fullscreen {}", msg, wp.0, lp.0, ST.lock().map(|s| s.mq_fullscreen).unwrap_or(false)));
    }
    let mut lp = lp;
    match msg {
        WM_IME_STARTCOMPOSITION => COMPOSING.store(true, Ordering::Relaxed),
        WM_IME_ENDCOMPOSITION => {
            COMPOSING.store(false, Ordering::Relaxed);
            IME_UNTIL.store(now_ms() + 150, Ordering::Relaxed);
            if let Ok(mut v) = IME.lock() {
                *v = ImeView::default();
            }
        }
        WM_IME_COMPOSITION => {
            let s = if lp.0 & GCS_COMPSTR_FLAG != 0 || lp.0 == 0 { read_composition(h) } else { String::new() };
            ime_log(format!("変換中の文字: {:?}", s));
            if let Ok(mut v) = IME.lock() {
                v.comp = s;
            }
        }
        WM_IME_NOTIFY => match wp.0 {
            IMN_OPENCANDIDATE | IMN_CHANGECANDIDATE => read_candidates(h),
            IMN_CLOSECANDIDATE => {
                if let Ok(mut v) = IME.lock() {
                    v.cands.clear();
                }
            }
            _ => {}
        },
        0x0281 /* WM_IME_SETCONTEXT */ => {
            // 全画面のときは、OS の変換窓を出さない (出ないので、自分で描く)
            if ST.lock().map(|s| s.mq_fullscreen).unwrap_or(false) {
                lp = LPARAM(lp.0 & !(0x8000_000Fu32 as i32 as isize) as isize);
            }
        }
        _ => {}
    }
    let orig = ORIG_PROC.load(Ordering::Relaxed);
    if orig == 0 {
        return unsafe { DefWindowProcW(h, msg, wp, lp) };
    }
    let f: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(orig) };
    unsafe { CallWindowProcW(f, h, msg, wp, lp) }
}

/// ウィンドウができたあとに 1 度だけ呼ぶ
pub fn install_ime_hook() {
    if ORIG_PROC.load(Ordering::Relaxed) != 0 {
        return;
    }
    let Some(h) = hwnd() else { return };
    unsafe {
        let prev = SetWindowLongPtrW(h, GWLP_WNDPROC, ime_proc as *const () as usize as isize);
        ORIG_PROC.store(prev, Ordering::Relaxed);
    }
}

/// 入力欄の位置 (ime_at が毎フレーム書く) : (x, y, 時刻)
pub static IME_POS: Mutex<(f32, f32, f64)> = Mutex::new((0.0, 0.0, -10.0));

/// 全画面のとき、変換中の文字と変換候補を、入力欄の下に描く。毎フレームの最後に呼ぶ
pub fn draw_ime_overlay() {
    use macroquad::prelude::*;
    let demo = std::env::var("KC_IME_DEMO").is_ok();
    if !demo && !ST.lock().map(|s| s.mq_fullscreen).unwrap_or(false) {
        return;
    }
    let (x, y, t) = *IME_POS.lock().unwrap();
    if get_time() - t > 0.1 {
        return;
    }
    let v = if demo { ImeView { comp: "へんかん".into(), cands: vec!["変換".into(), "返還".into(), "編官".into(), "へんかん".into()], sel: 1 } } else { IME.lock().unwrap().clone() };
    if v.comp.is_empty() && v.cands.is_empty() {
        return;
    }
    let u = screen_height() / 720.0;
    let fs = 15.0 * u;
    let mut cy = y + 6.0 * u;
    if !v.comp.is_empty() {
        let w = crate::gfx::text_w(&v.comp, fs) + 18.0 * u;
        let x0 = x.min(screen_width() - w - 8.0 * u).max(4.0 * u);
        draw_rectangle(x0, cy, w, 28.0 * u, crate::gfx::hex(0x1b1226, 0.98));
        draw_rectangle(x0, cy + 27.0 * u, w, 2.0 * u, crate::gfx::hex(crate::gfx::NPINK, 1.0));
        crate::gfx::text_l(&v.comp, x0 + 9.0 * u, cy + 20.0 * u, fs, WHITE);
        cy += 32.0 * u;
    }
    if !v.cands.is_empty() {
        let mut w = 0.0f32;
        for c in &v.cands {
            w = w.max(crate::gfx::text_w(c, fs));
        }
        let w = w + 56.0 * u;
        let rh = 26.0 * u;
        let x0 = x.min(screen_width() - w - 8.0 * u).max(4.0 * u);
        draw_rectangle(x0, cy, w, rh * v.cands.len() as f32 + 6.0 * u, crate::gfx::hex(0x1b1226, 0.98));
        for (i, c) in v.cands.iter().enumerate() {
            let ry = cy + 3.0 * u + rh * i as f32;
            if i == v.sel {
                draw_rectangle(x0 + 3.0 * u, ry, w - 6.0 * u, rh, crate::gfx::hex(crate::gfx::NPINK, 0.85));
            }
            crate::gfx::text_l(&(i + 1).to_string(), x0 + 12.0 * u, ry + 18.0 * u, 12.0 * u, crate::gfx::hex(0xffffff, 0.6));
            crate::gfx::text_l(c, x0 + 34.0 * u, ry + 18.0 * u, fs, WHITE);
        }
    }
}
