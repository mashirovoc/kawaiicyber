//! KAWAII//CYBER のインストーラー兼アンインストーラー (ゲームと同じ描画の仕組みで作った、自作のもの)。
//!
//! - 1 つの exe に、ゲームの全ファイル (payload.zip) を埋め込んである
//! - 普通に起動 → インストーラー / `Uninstall.exe` として (または --uninstall で) 起動 → アンインストーラー
//! - 管理者権限は要らない。ユーザーのフォルダ (%LOCALAPPDATA%\Programs\KAWAIICYBER) に入れる
//! - 試験用: --silent (画面なし) / --dir <場所> / --no-desktop / --remove-scores / --remove-settings
#![windows_subsystem = "windows"]

use macroquad::prelude::*;
use std::io::{Cursor, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const NAME: &str = "KAWAII//CYBER";
/// ファイル名・フォルダ名に使える名前 (スラッシュを避ける)
const SAFE_NAME: &str = "KAWAII CYBER";
const DIR_NAME: &str = "KAWAIICYBER";
const EXE: &str = "kawaiicyber.exe";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 「アプリと機能」の登録先。自分だけ = HKCU / このPCの全員 = HKLM
fn uninst_key(global: bool) -> String {
    format!(r"{}\Software\Microsoft\Windows\CurrentVersion\Uninstall\KAWAIICYBER", if global { "HKLM" } else { "HKCU" })
}
const NO_WINDOW: u32 = 0x0800_0000;

static PAYLOAD: &[u8] = include_bytes!("../payload.zip");
static FONT_RG: &[u8] = include_bytes!("../../dev/assets/fonts/LINESeedJP_TTF_Rg.ttf");
static FONT_BD: &[u8] = include_bytes!("../../dev/assets/fonts/LINESeedJP_TTF_Bd.ttf");
static CHIBI: &[u8] = include_bytes!("../../dev/assets/popchan_chibi.png");

// ---------------------------------------------------------------------------------------------
// 配色 (ゲームと同じ)
const NPINK: u32 = 0xff6fb5;
const CYAN: u32 = 0x6ccbf6;
const NMINT: u32 = 0x7ee8c0;
const NVIOLET: u32 = 0xb79cff;
const RED: u32 = 0xff5d73;

fn hex(c: u32, a: f32) -> Color {
    Color::new(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a)
}

// ---------------------------------------------------------------------------------------------
// 仕事 (インストール / アンインストール)。画面とは別のスレッドで動かす

#[derive(Default)]
struct Progress {
    /// 0..=1000
    pct: AtomicU32,
    done: AtomicBool,
    err: Mutex<Option<String>>,
    label: Mutex<String>,
    /// 管理者権限の別プロセスから、進み具合を伝えるためのファイル
    file: Mutex<Option<PathBuf>>,
}

impl Progress {
    fn set(&self, pct: f32, label: &str) {
        self.pct.store((pct.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
        *self.label.lock().unwrap() = label.to_string();
        if let Some(f) = self.file.lock().unwrap().as_ref() {
            let _ = std::fs::write(f, format!("{}\n{}", (pct.clamp(0.0, 1.0) * 1000.0) as u32, label));
        }
    }
}

/// パスの区切りを、Windows の  にそろえる (cmd などが、/ をオプションと読み違えないように)
fn norm(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().replace('/', "\\"))
}

fn default_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\".into())).join("Programs").join(DIR_NAME)
}

fn hidden(cmd: &mut Command) -> &mut Command {
    cmd.creation_flags(NO_WINDOW)
}

/// 作業の記録 (%TEMP%\kawaiicyber-setup.log)。止まったときの原因調べ用
fn log(msg: &str) {
    let f = std::env::temp_dir().join("kawaiicyber-setup.log");
    if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(o, "[{}] pid {} {}", t, std::process::id(), msg);
    }
}

/// 補助の命令を、窓なしで実行して、最大 20 秒待つ (固まっても、全体が止まらないように)。成功したら true
fn run_cmd(cmd: &mut Command, what: &str) -> bool {
    let t0 = std::time::Instant::now();
    let child = hidden(cmd).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    let Ok(mut child) = child else {
        log(&format!("{}: 起動できませんでした", what));
        return false;
    };
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                log(&format!("{}: 終了 {:?} ({:.1}s)", what, s.code(), t0.elapsed().as_secs_f32()));
                return s.success();
            }
            Ok(None) => {}
            Err(e) => {
                log(&format!("{}: 待てませんでした {}", what, e));
                return false;
            }
        }
        if t0.elapsed().as_secs() >= 20 {
            let _ = child.kill();
            log(&format!("{}: 20 秒たっても終わらないので止めました", what));
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

fn reg_add(global: bool, name: &str, kind: &str, value: &str) -> bool {
    run_cmd(Command::new("reg").args(["add", &uninst_key(global), "/v", name, "/t", kind, "/d", value, "/f"]), &format!("reg add {}", name))
}

/// すでに入っているか (入っていれば、その場所)
fn installed() -> Option<(PathBuf, bool)> {
    for global in [false, true] {
        let Ok(out) = hidden(Command::new("reg").args(["query", &uninst_key(global), "/v", "InstallLocation"])).output() else { continue };
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let Some(line) = text.lines().find(|l| l.contains("InstallLocation")) else { continue };
        let Some(v) = line.split("REG_SZ").nth(1) else { continue };
        let p = PathBuf::from(v.trim());
        if p.join(EXE).is_file() {
            return Some((p, global));
        }
    }
    None
}

fn global_default_dir() -> PathBuf {
    PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into())).join(DIR_NAME)
}

/// 管理者権限で、このインストーラーを別プロセスとして実行して、終わるまで待つ (Windows の許可の画面が出る)。
/// 進み具合は、ファイル経由で受け取る。許可されなかったときなどは Err
fn run_elevated(args: &str, p: &Progress) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let pf = std::env::temp_dir().join(format!("kawaiicyber-setup-{}.progress", std::process::id()));
    let _ = std::fs::remove_file(&pf);
    let full_args = format!("{} --progress-file \"{}\"", args, pf.display());
    let script = "try { $p = Start-Process -FilePath $env:KC_EXE -ArgumentList $env:KC_ARGS -Verb RunAs -PassThru -ErrorAction Stop; $p.WaitForExit(); exit $p.ExitCode } catch { Add-Content $env:KC_LOG (\"powershell: \" + $_.Exception.Message); exit 1223 }";
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]).env("KC_EXE", &exe).env("KC_ARGS", &full_args).env("KC_LOG", std::env::temp_dir().join("kawaiicyber-setup.log"));
    log(&format!("管理者権限で起動: {}", full_args));
    let mut child = hidden(&mut c).spawn().map_err(|e| format!("管理者として起動できませんでした: {}", e))?;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if let Ok(t) = std::fs::read_to_string(&pf) {
            let mut it = t.splitn(2, '\n');
            if let (Some(n), Some(l)) = (it.next().and_then(|n| n.trim().parse::<f32>().ok()), it.next()) {
                p.pct.store(n as u32, Ordering::Relaxed);
                *p.label.lock().unwrap() = l.to_string();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    };
    let _ = std::fs::remove_file(&pf);
    log(&format!("管理者権限の作業が終わりました: {:?}", status.code()));
    match status.code() {
        Some(0) => {
            // 作業用のプロセスは、最後の「完了」を書いてすぐ終わるので、こちらで 100% にする (しないと、途中の値のまま止まる)
            p.pct.store(1000, Ordering::Relaxed);
            *p.label.lock().unwrap() = "完了".to_string();
            Ok(())
        }
        Some(1223) => Err("管理者権限の許可が、キャンセルされました。「このPCの全員」を使うには、許可が必要です。".into()),
        c => Err(format!("管理者権限での作業に失敗しました (コード {:?})。", c)),
    }
}

fn powershell(script: &str, envs: &[(&str, String)]) {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    for (k, v) in envs {
        c.env(k, v);
    }
    run_cmd(&mut c, "powershell (ショートカット)");
}

fn payload_names() -> Vec<String> {
    let Ok(z) = zip::ZipArchive::new(Cursor::new(PAYLOAD)) else { return Vec::new() };
    z.file_names().filter_map(|s| s.ok().map(|s| s.to_string())).collect()
}

fn do_install(dir: &Path, desktop: bool, global: bool, p: &Progress) -> Result<(), String> {
    log(&format!("インストール開始: {} (全員向け: {})", dir.display(), global));
    let dir = &norm(dir);
    let dir = dir.as_path();
    p.set(0.0, "準備しています");
    std::fs::create_dir_all(dir).map_err(|e| format!("フォルダを作れませんでした: {}", e))?;
    let mut z = zip::ZipArchive::new(Cursor::new(PAYLOAD)).map_err(|e| format!("インストーラーが壊れています: {}", e))?;
    let total: u64 = (0..z.len()).filter_map(|i| z.by_index(i).ok().map(|f| f.size())).sum::<u64>().max(1);
    let mut done: u64 = 0;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        // 平らなファイルだけ。フォルダを抜けるような名前は受け付けない
        let name = f.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let Some(fname) = name.rsplit('/').next().filter(|n| !n.is_empty() && *n != "..") else { continue };
        p.set(done as f32 / total as f32 * 0.9, &format!("{} を書き出しています", fname));
        let target = dir.join(fname);
        let tmp = dir.join(format!("{}.part", fname));
        {
            let mut out = std::fs::File::create(&tmp).map_err(|e| format!("{} を書けませんでした: {}", fname, e))?;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| format!("{} を書けませんでした: {}", fname, e))?;
                done += n as u64;
                p.set(done as f32 / total as f32 * 0.9, &format!("{} を書き出しています", fname));
            }
        }
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{} を置き換えられませんでした。ゲームを終了してから、もう一度お試しください。", fname));
        }
    }
    p.set(0.92, "仕上げをしています");
    // 曲のフォルダは、ここでは作らない (ゲームが、ユーザーごとの %LOCALAPPDATA%\kawaiicyber\scores に作る)
    // アンインストーラー (このインストーラー自身のコピー)
    if let Ok(me) = std::env::current_exe() {
        let un = dir.join("Uninstall.exe");
        if me != un {
            let _ = std::fs::copy(&me, &un);
        }
    }
    // ショートカット (スタートメニューと、お好みでデスクトップ)
    let script = r#"
$ws = New-Object -ComObject WScript.Shell
$dir = $env:KC_DIR
$all = $env:KC_GLOBAL -eq '1'
$prog = Join-Path ([Environment]::GetFolderPath($(if ($all) { 'CommonPrograms' } else { 'Programs' }))) $env:KC_SAFE
New-Item -ItemType Directory -Force $prog | Out-Null
$s = $ws.CreateShortcut((Join-Path $prog ($env:KC_SAFE + '.lnk')))
$s.TargetPath = Join-Path $dir 'kawaiicyber.exe'; $s.WorkingDirectory = $dir; $s.IconLocation = (Join-Path $dir 'kawaiicyber.exe') + ',0'; $s.Save()
$u = $ws.CreateShortcut((Join-Path $prog 'アンインストール.lnk'))
$u.TargetPath = Join-Path $dir 'Uninstall.exe'; $u.WorkingDirectory = $dir; $u.Save()
$desk = Join-Path ([Environment]::GetFolderPath($(if ($all) { 'CommonDesktopDirectory' } else { 'Desktop' }))) ($env:KC_SAFE + '.lnk')
if ($env:KC_DESKTOP -eq '1') {
  $d = $ws.CreateShortcut($desk)
  $d.TargetPath = Join-Path $dir 'kawaiicyber.exe'; $d.WorkingDirectory = $dir; $d.IconLocation = (Join-Path $dir 'kawaiicyber.exe') + ',0'; $d.Save()
} elseif (Test-Path $desk) { Remove-Item $desk -Force }
"#;
    powershell(script, &[("KC_DIR", dir.display().to_string()), ("KC_SAFE", SAFE_NAME.to_string()), ("KC_DESKTOP", if desktop { "1" } else { "0" }.to_string()), ("KC_GLOBAL", if global { "1" } else { "0" }.to_string())]);
    p.set(0.97, "登録しています");
    // 「アプリと機能」に出す
    let kb = std::fs::read_dir(dir).map(|r| r.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum::<u64>() / 1024).unwrap_or(0);
    if !reg_add(global, "DisplayName", "REG_SZ", NAME) {
        return Err("「アプリと機能」への登録に失敗しました。このPCの全員向けには、管理者権限が必要です。".into());
    }
    reg_add(global, "DisplayVersion", "REG_SZ", VERSION);
    reg_add(global, "Publisher", "REG_SZ", NAME);
    reg_add(global, "DisplayIcon", "REG_SZ", &dir.join(EXE).display().to_string());
    reg_add(global, "InstallLocation", "REG_SZ", &dir.display().to_string());
    reg_add(global, "UninstallString", "REG_SZ", &format!("\"{}\" --uninstall", dir.join("Uninstall.exe").display()));
    reg_add(global, "EstimatedSize", "REG_DWORD", &kb.to_string());
    reg_add(global, "NoModify", "REG_DWORD", "1");
    reg_add(global, "NoRepair", "REG_DWORD", "1");
    p.set(1.0, "完了");
    log("インストール完了");
    Ok(())
}

fn do_uninstall(dir: &Path, remove_scores: bool, remove_settings: bool, global: bool, p: &Progress) -> Result<(), String> {
    log(&format!("アンインストール開始: {} (全員向け: {})", dir.display(), global));
    let dir = &norm(dir);
    let dir = dir.as_path();
    p.set(0.05, "ファイルを削除しています");
    let mut names = payload_names();
    names.push("Uninstall.exe".into());
    let n = names.len().max(1);
    for (i, name) in names.iter().enumerate() {
        if name == "Uninstall.exe" {
            continue; // 自分自身は、終わってから消す
        }
        let f = dir.join(name);
        if f.exists() {
            std::fs::remove_file(&f).map_err(|e| format!("{} を削除できません。ゲームを終了してから、もう一度お試しください。({})", name, e))?;
        }
        p.set(0.05 + 0.5 * (i + 1) as f32 / n as f32, &format!("{} を削除しました", name));
    }
    p.set(0.6, "ショートカットを削除しています");
    let script = r#"
$all = $env:KC_GLOBAL -eq '1'
$prog = Join-Path ([Environment]::GetFolderPath($(if ($all) { 'CommonPrograms' } else { 'Programs' }))) $env:KC_SAFE
if (Test-Path $prog) { Remove-Item $prog -Recurse -Force }
$desk = Join-Path ([Environment]::GetFolderPath($(if ($all) { 'CommonDesktopDirectory' } else { 'Desktop' }))) ($env:KC_SAFE + '.lnk')
if (Test-Path $desk) { Remove-Item $desk -Force }
"#;
    powershell(script, &[("KC_SAFE", SAFE_NAME.to_string()), ("KC_GLOBAL", if global { "1" } else { "0" }.to_string())]);
    p.set(0.75, "登録を削除しています");
    run_cmd(Command::new("reg").args(["delete", &uninst_key(global), "/f"]), "reg delete");
    p.set(0.85, "ユーザーのデータを確認しています");
    remove_user_data(remove_scores, remove_settings);
    p.set(1.0, "完了");
    log("アンインストール完了");
    Ok(())
}

/// ユーザーごとのデータの削除: 曲 (%LOCALAPPDATA%\kawaiicyber\scores と画像のキャッシュ) / 設定とベストスコア (%APPDATA%\kawaiicyber)
fn remove_user_data(scores: bool, settings: bool) {
    if scores {
        if let Ok(l) = std::env::var("LOCALAPPDATA") {
            let k = Path::new(&l).join("kawaiicyber");
            let _ = std::fs::remove_dir_all(k.join("scores"));
            let _ = std::fs::remove_dir(&k);
        }
    }
    if settings {
        if let Ok(a) = std::env::var("APPDATA") {
            let _ = std::fs::remove_dir_all(Path::new(&a).join("kawaiicyber"));
        }
    }
}

/// 自分自身 (Uninstall.exe) とフォルダを、終了したあとに消す
fn self_delete(dir: &Path) {
    let dir = &norm(dir);
    let un = dir.join("Uninstall.exe");
    // 自分が終了して、ファイルの鍵が外れるまで、繰り返し消そうとする (最大 60 秒)
    let cmd = format!("for /l %i in (1,1,60) do @if exist \"{u}\" (del /f /q \"{u}\" >nul 2>&1 & ping -n 2 127.0.0.1 >nul) & rmdir \"{d}\" >nul 2>&1", u = un.display(), d = dir.display());
    let _ = hidden(Command::new("cmd").raw_arg(format!("/C \"{}\"", cmd))).spawn();
}

// ---------------------------------------------------------------------------------------------
// 画面

struct Ui {
    font: Font,
    font_b: Font,
    chibi: Texture2D,
}

impl Ui {
    fn text(&self, s: &str, x: f32, y: f32, size: f32, c: Color, bold: bool) {
        let dpi = screen_dpi_scale();
        let q = (size * dpi).round().max(1.0) as u16;
        draw_text_ex(s, x, y, TextParams { font: Some(if bold { &self.font_b } else { &self.font }), font_size: q, font_scale: size / q as f32, color: c, ..Default::default() });
    }
    fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        let dpi = screen_dpi_scale();
        let q = (size * dpi).round().max(1.0) as u16;
        measure_text(s, Some(if bold { &self.font_b } else { &self.font }), q, size / q as f32).width
    }
    fn text_c(&self, s: &str, cx: f32, y: f32, size: f32, c: Color, bold: bool) {
        self.text(s, cx - self.width(s, size, bold) * 0.5, y, size, c, bold);
    }
    /// 長い文字列を、幅に収まるように、まん中を省略する
    fn fit(&self, s: &str, size: f32, max: f32) -> String {
        if self.width(s, size, false) <= max {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let mut keep = chars.len();
        while keep > 8 {
            keep -= 1;
            let head = keep / 3;
            let t: String = chars[..head].iter().collect::<String>() + "…" + &chars[chars.len() - (keep - head)..].iter().collect::<String>();
            if self.width(&t, size, false) <= max {
                return t;
            }
        }
        s.to_string()
    }
}

fn grad_rect(x: f32, y: f32, w: f32, h: f32, top: Color, bottom: Color) {
    let v = |px, py, c: Color| Vertex::new(px, py, 0.0, 0.0, 0.0, c);
    draw_mesh(&Mesh { vertices: vec![v(x, y, top), v(x + w, y, top), v(x + w, y + h, bottom), v(x, y + h, bottom)], indices: vec![0, 1, 2, 0, 2, 3], texture: None });
}

fn slant_grad(x: f32, y: f32, w: f32, h: f32, skew: f32, l: Color, r: Color) {
    let v = |p: Vec2, c: Color| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c);
    draw_mesh(&Mesh {
        vertices: vec![v(vec2(x + skew, y), l), v(vec2(x + w, y), r), v(vec2(x + w - skew, y + h), r), v(vec2(x, y + h), l)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    });
}

fn slant_outline(x: f32, y: f32, w: f32, h: f32, skew: f32, th: f32, c: Color) {
    let (a, b, cc, d) = (vec2(x + skew, y), vec2(x + w, y), vec2(x + w - skew, y + h), vec2(x, y + h));
    for (p, q) in [(a, b), (b, cc), (cc, d), (d, a)] {
        draw_line(p.x, p.y, q.x, q.y, th, c);
    }
}

fn glow(cx: f32, cy: f32, r: f32, c: Color) {
    for i in 0..14 {
        let k = i as f32 / 14.0;
        draw_circle(cx, cy, r * (1.0 - k), Color::new(c.r, c.g, c.b, c.a * 0.09));
    }
}

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E3779B1) ^ 0x85EBCA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B3C6D);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65535.0
}

/// ゲームと同じ、うめ色の背景 (光の玉・グリッド・浮かぶ三角形)
fn background(t: f32) {
    let (w, h) = (screen_width(), screen_height());
    grad_rect(0.0, 0.0, w, h, hex(0x0c0710, 1.0), hex(0x1a0f22, 1.0));
    glow(w * (0.10 + 0.03 * (t * 0.17).sin()), h * (0.2 + 0.04 * (t * 0.13).cos()), h * 0.8, hex(NPINK, 0.20));
    glow(w * (0.92 + 0.03 * (t * 0.11).cos()), h * (0.9 + 0.03 * (t * 0.19).sin()), h * 0.85, hex(CYAN, 0.17));
    let step = (h / 11.0).max(36.0);
    let off = (t * 8.0) % step;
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
    for i in 0..16u32 {
        let sp = 0.012 + hash(i + 900) * 0.03;
        let py = 1.1 - (hash(i + 100) + t * sp).rem_euclid(1.2);
        let px = hash(i + 200) * w + (t * 0.3 + i as f32).sin() * 14.0;
        let r = (14.0 + hash(i + 300) * 50.0) * (h / 460.0);
        let a = (0.04 + hash(i + 400) * 0.06) * (1.0 - (py - 0.5).abs() * 1.2).clamp(0.0, 1.0);
        let rot = t * (0.1 + hash(i + 500) * 0.3) * if i % 2 == 0 { 1.0 } else { -1.0 };
        let c = if i % 3 == 0 { hex(CYAN, a) } else { hex(NPINK, a) };
        let p = |k: f32| vec2(px + (rot + k * 2.0944).cos() * r, py * h + (rot + k * 2.0944).sin() * r);
        draw_triangle(p(0.0), p(1.0), p(2.0), c);
    }
}

struct Button {
    r: Rect,
    label: String,
    primary: bool,
    enabled: bool,
}

/// 斜めのボタン。押されたら true
fn button(ui: &Ui, b: &Button, m: Vec2, click: bool, u: f32) -> bool {
    let hot = b.r.contains(m) && b.enabled;
    let sk = 10.0 * u;
    let a = if b.enabled { 1.0 } else { 0.35 };
    if b.primary {
        let (l, r) = if hot { (hex(0xff8cba, a), hex(NVIOLET, a)) } else { (hex(NPINK, a), hex(NVIOLET, a * 0.9)) };
        slant_grad(b.r.x, b.r.y, b.r.w, b.r.h, sk, l, r);
        ui.text_c(&b.label, b.r.x + b.r.w * 0.5, b.r.y + b.r.h * 0.5 + 5.5 * u, 15.0 * u, hex(0x2a1330, a), true);
    } else {
        slant_grad(b.r.x, b.r.y, b.r.w, b.r.h, sk, hex(0x2a1c38, 0.9 * a), hex(0x1c1228, 0.9 * a));
        slant_outline(b.r.x, b.r.y, b.r.w, b.r.h, sk, if hot { 2.0 } else { 1.2 }, hex(if hot { NPINK } else { 0xffffff }, if hot { 1.0 } else { 0.25 } * a));
        ui.text_c(&b.label, b.r.x + b.r.w * 0.5, b.r.y + b.r.h * 0.5 + 5.0 * u, 13.0 * u, hex(0xffffff, 0.92 * a), false);
    }
    hot && click
}

/// チェックボックス。押されたら反転した値を返す
fn checkbox(ui: &Ui, x: f32, y: f32, label: &str, on: bool, m: Vec2, click: bool, u: f32) -> bool {
    let box_r = Rect::new(x, y, 20.0 * u, 20.0 * u);
    let hit = Rect::new(x, y - 4.0 * u, 20.0 * u + 12.0 * u + ui.width(label, 13.0 * u, false), 28.0 * u);
    let hot = hit.contains(m);
    draw_rectangle(box_r.x, box_r.y, box_r.w, box_r.h, hex(0x120a1c, 0.9));
    draw_rectangle_lines(box_r.x, box_r.y, box_r.w, box_r.h, 1.6, hex(if on || hot { NPINK } else { 0xffffff }, if on || hot { 1.0 } else { 0.35 }));
    if on {
        draw_line(x + 4.5 * u, y + 10.5 * u, x + 8.5 * u, y + 15.0 * u, 2.6, hex(NMINT, 1.0));
        draw_line(x + 8.5 * u, y + 15.0 * u, x + 16.0 * u, y + 5.5 * u, 2.6, hex(NMINT, 1.0));
    }
    ui.text(label, x + 30.0 * u, y + 15.5 * u, 13.0 * u, hex(0xffffff, 0.9), false);
    if hot && click { !on } else { on }
}

fn progress_bar(x: f32, y: f32, w: f32, h: f32, v: f32, u: f32) {
    slant_grad(x, y, w, h, 6.0 * u, hex(0xffffff, 0.08), hex(0xffffff, 0.08));
    let fw = (w * v.clamp(0.0, 1.0)).max(0.0);
    if fw > 8.0 * u {
        slant_grad(x, y, fw, h, 6.0 * u, hex(NPINK, 1.0), hex(CYAN, 1.0));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Welcome,
    Working,
    Done,
    UWelcome,
    UWorking,
    UDone,
}

/// 左のキャラクターの面
fn left_panel(ui: &Ui, t: f32, w: f32, h: f32, u: f32) {
    let pw = 250.0 * u;
    draw_rectangle(0.0, 0.0, pw, h, hex(0x0a0510, 0.45));
    draw_line(pw, 0.0, pw, h, 1.0, hex(NPINK, 0.25));
    glow(pw * 0.5, h * 0.62, 130.0 * u, hex(NPINK, 0.18));
    let ch = 250.0 * u;
    let cw = ch * ui.chibi.width() / ui.chibi.height();
    let bob = (t * 2.2).sin() * 4.0 * u;
    draw_texture_ex(&ui.chibi, pw * 0.5 - cw * 0.5, h - ch - 28.0 * u + bob, WHITE, DrawTextureParams { dest_size: Some(vec2(cw, ch)), rotation: (t * 1.6).sin() * 0.03, ..Default::default() });
    ui.text_c(&format!("v{}", VERSION), pw * 0.5, h - 12.0 * u, 10.5 * u, hex(0xffffff, 0.35), false);
    let _ = w;
}

fn window_conf() -> Conf {
    Conf {
        window_title: "KAWAII//CYBER セットアップ".to_owned(),
        window_width: 760,
        window_height: 460,
        window_resizable: false,
        high_dpi: true,
        sample_count: 4,
        ..Default::default()
    }
}

/// 試験用の引数
struct Args {
    uninstall: bool,
    silent: bool,
    dir: Option<PathBuf>,
    desktop: bool,
    remove_scores: bool,
    remove_settings: bool,
    global: bool,
    progress_file: Option<PathBuf>,
}

fn parse_args() -> Args {
    let mut a = Args { uninstall: false, silent: false, dir: None, desktop: true, remove_scores: false, remove_settings: false, global: false, progress_file: None };
    let me_is_uninstaller = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase() == "uninstall.exe")).unwrap_or(false);
    a.uninstall = me_is_uninstaller;
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--uninstall" => a.uninstall = true,
            "--silent" => a.silent = true,
            "--dir" => a.dir = it.next().map(PathBuf::from),
            "--no-desktop" => a.desktop = false,
            "--remove-scores" => a.remove_scores = true,
            "--remove-settings" => a.remove_settings = true,
            "--global" => a.global = true,
            "--progress-file" => a.progress_file = it.next().map(PathBuf::from),
            _ => {}
        }
    }
    a
}

/// 画面なし (--silent) のときは、窓を一切作らない (管理者権限の作業用に起動されるとき、黒い窓が一瞬出ないように)。
/// そのため、macroquad の main 属性は使わず、必要なときだけ窓を作る
fn main() {
    let args = parse_args();
    // 画面なしの試験 (終了コード 0 = 成功)
    if args.silent {
        let p = Progress::default();
        *p.file.lock().unwrap() = args.progress_file.clone();
        let r = if args.uninstall {
            let dir = args.dir.clone().or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf()))).unwrap_or_else(default_dir);
            let r = do_uninstall(&dir, args.remove_scores, args.remove_settings, args.global, &p);
            self_delete(&dir);
            r
        } else {
            do_install(&args.dir.clone().unwrap_or_else(|| if args.global { global_default_dir() } else { default_dir() }), args.desktop, args.global, &p)
        };
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    macroquad::Window::from_config(window_conf(), run(args));
}

async fn run(args: Args) {
    let ui = Ui {
        font: load_ttf_font_from_bytes(FONT_RG).expect("font"),
        font_b: load_ttf_font_from_bytes(FONT_BD).expect("font"),
        chibi: {
            let t = Texture2D::from_file_with_format(CHIBI, None);
            t.set_filter(FilterMode::Linear);
            t
        },
    };

    let existing_info = installed();
    let existing = existing_info.as_ref().map(|e| e.0.clone());
    // 入れ方: 自分だけ / このPCの全員 (管理者権限)。すでに入っていれば、その入れ方
    let mut global = args.global || existing_info.as_ref().map(|e| e.1).unwrap_or(false);
    let mut dir = args.dir.clone().or_else(|| existing.clone()).unwrap_or_else(|| if global { global_default_dir() } else { default_dir() });
    let mut dir_custom = args.dir.is_some() || existing.is_some();
    let uninstall_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).unwrap_or_else(default_dir);
    let uninstall_global = existing_info.as_ref().map(|e| e.1).unwrap_or(false) || std::env::var("KC_INST_GLOBAL").is_ok() || uninstall_dir.starts_with(std::env::var("ProgramFiles").unwrap_or_default());
    let mut page = if args.uninstall { Page::UWelcome } else { Page::Welcome };
    let mut desktop = true;
    let (mut rm_scores, mut rm_settings) = (false, false);
    let progress: Arc<Progress> = Arc::new(Progress::default());
    let mut shown_pct = 0.0f32;
    let t0 = get_time();
    let mut launched = false;

    // 試験用: ページを指定してスクリーンショットを撮る
    let shot = std::env::var("KC_INST_SHOT").ok();
    if let Ok(p) = std::env::var("KC_INST_PAGE") {
        page = match p.as_str() {
            "working" => Page::Working,
            "done" => Page::Done,
            "uwelcome" => Page::UWelcome,
            "uworking" => Page::UWorking,
            "udone" => Page::UDone,
            _ => page,
        };
        if matches!(page, Page::Working | Page::UWorking) {
            progress.set(0.42, "kawaiicyber.exe を書き出しています");
        }
    }

    loop {
        let t = (get_time() - t0) as f32;
        let (w, h) = (screen_width(), screen_height());
        let u = h / 460.0;
        let m = {
            let (mx, my) = mouse_position();
            vec2(mx, my)
        };
        let click = is_mouse_button_pressed(MouseButton::Left);

        background(t);
        left_panel(&ui, t, w, h, u);
        let cx0 = 250.0 * u + 36.0 * u; // 右側の左端
        let cw = w - cx0 - 36.0 * u;

        // 見出し
        ui.text(NAME, cx0, 78.0 * u, 34.0 * u, WHITE, true);
        for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
            ui.text(NAME, cx0 + dx, 78.0 * u + dy, 34.0 * u, hex(NPINK, 0.12), true);
        }
        let sub = match page {
            Page::Welcome | Page::Working | Page::Done => if existing.is_some() { "アップデート" } else { "インストーラー" },
            _ => "アンインストーラー",
        };
        slant_grad(cx0, 92.0 * u, ui.width(sub, 11.5 * u, true) + 24.0 * u, 20.0 * u, 5.0 * u, hex(NPINK, 0.9), hex(NVIOLET, 0.9));
        ui.text(sub, cx0 + 12.0 * u, 106.5 * u, 11.5 * u, hex(0x2a1330, 1.0), true);

        let mut next: Option<Page> = None;
        let by = h - 62.0 * u; // ボタンの行
        // 試験用 (KC_INST_AUTO=1): 最初の画面を自動で進め、終わりの画面に着いたら、そこまでの経過を記録して終了する
        if std::env::var("KC_INST_AUTO").is_ok() {
            match page {
                Page::Welcome if t > 0.5 => next = Some(Page::Working),
                Page::UWelcome if t > 0.5 => next = Some(Page::UWorking),
                Page::Done | Page::UDone => {
                    if let Ok(f) = std::env::var("KC_INST_LOG") {
                        let _ = std::fs::write(f, format!("reached {} at {:.1}s", if page == Page::Done { "Done" } else { "UDone" }, t));
                    }
                    break;
                }
                _ => {}
            }
        }
        match page {
            Page::Welcome => {
                ui.text("インストール先", cx0, 160.0 * u, 12.0 * u, hex(0xffffff, 0.55), false);
                slant_grad(cx0, 170.0 * u, cw - 96.0 * u, 34.0 * u, 7.0 * u, hex(0x120a1c, 0.92), hex(0x1c1228, 0.92));
                ui.text(&ui.fit(&dir.display().to_string(), 12.5 * u, cw - 96.0 * u - 30.0 * u), cx0 + 16.0 * u, 192.0 * u, 12.5 * u, hex(0xffffff, 0.92), false);
                if button(&ui, &Button { r: Rect::new(cx0 + cw - 88.0 * u, 170.0 * u, 88.0 * u, 34.0 * u), label: "変更".into(), primary: false, enabled: true }, m, click, u) {
                    if let Some(p) = rfd::FileDialog::new().set_title("インストール先のフォルダを選んでください").pick_folder() {
                        // 選んだフォルダの中に、専用のフォルダを作る (他のファイルと混ざらないように)
                        dir = if p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(DIR_NAME)).unwrap_or(false) { p } else { p.join(DIR_NAME) };
                        dir_custom = true;
                    }
                }
                // 入れ方 (すでに入っているときは、いまの入れ方のまま)
                let scope_locked = existing.is_some();
                for (i, (label, g)) in [("自分だけ", false), ("このPCの全員 (管理者権限)", true)].iter().enumerate() {
                    let x = cx0 + i as f32 * 170.0 * u;
                    let on = global == *g;
                    let r = Rect::new(x, 222.0 * u, 160.0 * u + if *g { 40.0 * u } else { 0.0 }, 26.0 * u);
                    let hot = r.contains(m) && !scope_locked;
                    draw_circle_lines(x + 9.0 * u, 235.0 * u, 8.0 * u, 1.6, hex(if on || hot { NPINK } else { 0xffffff }, if on || hot { 1.0 } else { 0.35 }));
                    if on {
                        draw_circle(x + 9.0 * u, 235.0 * u, 4.2 * u, hex(NPINK, 1.0));
                    }
                    ui.text(label, x + 24.0 * u, 240.0 * u, 12.5 * u, hex(0xffffff, if scope_locked && !on { 0.3 } else { 0.9 }), false);
                    if hot && click && global != *g {
                        global = *g;
                        if !dir_custom {
                            dir = if global { global_default_dir() } else { default_dir() };
                        }
                    }
                }
                desktop = checkbox(&ui, cx0, 262.0 * u, "デスクトップにショートカットを作る", desktop, m, click, u);
                let note = if existing.is_some() { "いまの版を上書きします。取り込んだ曲と設定は、そのまま残ります。" } else { "取り込んだ曲は、ユーザーごとのフォルダ (AppData) に入り、更新しても残ります。" };
                ui.text(note, cx0, 312.0 * u, 11.5 * u, hex(0xffffff, 0.5), false);
                if global {
                    ui.text("インストールを押すと、Windows の許可の画面が出ます。", cx0, 332.0 * u, 11.5 * u, hex(NMINT, 0.8), false);
                }
                if button(&ui, &Button { r: Rect::new(cx0 + cw - 190.0 * u, by, 190.0 * u, 44.0 * u), label: if existing.is_some() { "アップデート".into() } else { "インストール".into() }, primary: true, enabled: true }, m, click, u) || (shot.is_none() && is_key_pressed(KeyCode::Enter)) {
                    next = Some(Page::Working);
                }
                if button(&ui, &Button { r: Rect::new(cx0, by, 110.0 * u, 44.0 * u), label: "閉じる".into(), primary: false, enabled: true }, m, click, u) {
                    break;
                }
            }
            Page::Working | Page::UWorking => {
                let v = progress.pct.load(Ordering::Relaxed) as f32 / 1000.0;
                shown_pct += (v - shown_pct) * (1.0 - (-get_frame_time() * 10.0).exp());
                let title = if page == Page::Working { "インストールしています…" } else { "削除しています…" };
                ui.text(title, cx0, 180.0 * u, 18.0 * u, WHITE, true);
                progress_bar(cx0, 202.0 * u, cw, 16.0 * u, shown_pct, u);
                ui.text(&format!("{}%", (shown_pct * 100.0).round() as i32), cx0 + cw - 40.0 * u, 244.0 * u, 12.0 * u, hex(0xffffff, 0.6), false);
                let label = progress.label.lock().unwrap().clone();
                ui.text(&ui.fit(&label, 12.0 * u, cw - 60.0 * u), cx0, 244.0 * u, 12.0 * u, hex(0xffffff, 0.6), false);
                if progress.done.load(Ordering::Relaxed) && shown_pct > 0.985 {
                    next = Some(if page == Page::Working { Page::Done } else { Page::UDone });
                }
            }
            Page::Done => {
                let err = progress.err.lock().unwrap().clone();
                match err {
                    None => {
                        ui.text("インストールが終わりました", cx0, 182.0 * u, 20.0 * u, hex(NMINT, 1.0), true);
                        ui.text("さっそく遊んでみましょう", cx0, 214.0 * u, 12.5 * u, hex(0xffffff, 0.7), false);
                        if button(&ui, &Button { r: Rect::new(cx0 + cw - 190.0 * u, by, 190.0 * u, 44.0 * u), label: "起動する".into(), primary: true, enabled: true }, m, click, u) {
                            let _ = Command::new(dir.join(EXE)).current_dir(&dir).spawn();
                            launched = true;
                            break;
                        }
                        if button(&ui, &Button { r: Rect::new(cx0, by, 110.0 * u, 44.0 * u), label: "閉じる".into(), primary: false, enabled: true }, m, click, u) {
                            break;
                        }
                    }
                    Some(e) => {
                        ui.text("インストールできませんでした", cx0, 182.0 * u, 20.0 * u, hex(RED, 1.0), true);
                        // 長い説明は折り返す
                        let mut y = 214.0 * u;
                        let mut line = String::new();
                        for ch in e.chars() {
                            line.push(ch);
                            if ui.width(&line, 12.5 * u, false) > cw {
                                ui.text(&line, cx0, y, 12.5 * u, hex(0xffffff, 0.75), false);
                                y += 20.0 * u;
                                line.clear();
                            }
                        }
                        ui.text(&line, cx0, y, 12.5 * u, hex(0xffffff, 0.75), false);
                        if button(&ui, &Button { r: Rect::new(cx0 + cw - 190.0 * u, by, 190.0 * u, 44.0 * u), label: "もどる".into(), primary: true, enabled: true }, m, click, u) {
                            *progress.err.lock().unwrap() = None;
                            progress.done.store(false, Ordering::Relaxed);
                            shown_pct = 0.0;
                            next = Some(Page::Welcome);
                        }
                        if button(&ui, &Button { r: Rect::new(cx0, by, 110.0 * u, 44.0 * u), label: "閉じる".into(), primary: false, enabled: true }, m, click, u) {
                            break;
                        }
                    }
                }
            }
            Page::UWelcome => {
                ui.text("KAWAII//CYBER を削除します", cx0, 170.0 * u, 18.0 * u, WHITE, true);
                ui.text(&ui.fit(&uninstall_dir.display().to_string(), 12.0 * u, cw), cx0, 196.0 * u, 12.0 * u, hex(0xffffff, 0.5), false);
                if uninstall_global {
                    ui.text("このPCの全員向けに入っています。", cx0, 300.0 * u, 11.5 * u, hex(NMINT, 0.8), false);
                    ui.text("アンインストールを押すと、Windows の許可の画面が出ます。", cx0, 320.0 * u, 11.5 * u, hex(NMINT, 0.8), false);
                }
                rm_scores = checkbox(&ui, cx0, 226.0 * u, "取り込んだ曲も削除する", rm_scores, m, click, u);
                rm_settings = checkbox(&ui, cx0, 258.0 * u, "設定とベストスコアも削除する", rm_settings, m, click, u);
                if button(&ui, &Button { r: Rect::new(cx0 + cw - 190.0 * u, by, 190.0 * u, 44.0 * u), label: "アンインストール".into(), primary: true, enabled: true }, m, click, u) {
                    next = Some(Page::UWorking);
                }
                if button(&ui, &Button { r: Rect::new(cx0, by, 110.0 * u, 44.0 * u), label: "キャンセル".into(), primary: false, enabled: true }, m, click, u) {
                    break;
                }
            }
            Page::UDone => {
                let err = progress.err.lock().unwrap().clone();
                match err {
                    None => {
                        ui.text("削除しました", cx0, 182.0 * u, 20.0 * u, hex(NMINT, 1.0), true);
                        ui.text("ご利用ありがとうございました。", cx0, 214.0 * u, 12.5 * u, hex(0xffffff, 0.7), false);
                    }
                    Some(e) => {
                        ui.text("削除できませんでした", cx0, 182.0 * u, 20.0 * u, hex(RED, 1.0), true);
                        let mut y = 214.0 * u;
                        let mut line = String::new();
                        for ch in e.chars() {
                            line.push(ch);
                            if ui.width(&line, 12.5 * u, false) > cw {
                                ui.text(&line, cx0, y, 12.5 * u, hex(0xffffff, 0.75), false);
                                y += 20.0 * u;
                                line.clear();
                            }
                        }
                        ui.text(&line, cx0, y, 12.5 * u, hex(0xffffff, 0.75), false);
                    }
                }
                if button(&ui, &Button { r: Rect::new(cx0 + cw - 190.0 * u, by, 190.0 * u, 44.0 * u), label: "閉じる".into(), primary: true, enabled: true }, m, click, u) {
                    break;
                }
            }
        }

        if let Some(n) = next {
            match n {
                Page::Working => {
                    let (p, d, dk, gl) = (progress.clone(), dir.clone(), desktop, global);
                    progress.done.store(false, Ordering::Relaxed);
                    shown_pct = 0.0;
                    std::thread::spawn(move || {
                        let r = if gl {
                            // 管理者権限の別プロセスに任せる
                            run_elevated(&format!("--silent --global --dir \"{}\"{}", d.display(), if dk { "" } else { " --no-desktop" }), &p)
                        } else {
                            do_install(&d, dk, false, &p)
                        };
                        if let Err(e) = r {
                            *p.err.lock().unwrap() = Some(e);
                        }
                        p.done.store(true, Ordering::Relaxed);
                    });
                }
                Page::UWorking => {
                    let (p, d, rs, rt, gl) = (progress.clone(), uninstall_dir.clone(), rm_scores, rm_settings, uninstall_global);
                    progress.done.store(false, Ordering::Relaxed);
                    shown_pct = 0.0;
                    std::thread::spawn(move || {
                        let r = if gl {
                            // 管理者権限の側は、プログラムの削除だけ。ユーザーのデータは、こちら (いまのユーザー) で消す
                            let r = run_elevated(&format!("--uninstall --silent --global --dir \"{}\"", d.display()), &p);
                            if r.is_ok() {
                                remove_user_data(rs, rt);
                            }
                            r
                        } else {
                            do_uninstall(&d, rs, rt, false, &p)
                        };
                        if let Err(e) = r {
                            *p.err.lock().unwrap() = Some(e);
                        }
                        p.done.store(true, Ordering::Relaxed);
                    });
                }
                _ => {}
            }
            page = n;
        }

        if let Some(path) = &shot {
            if t > 1.2 {
                get_screen_data().export_png(path);
                break;
            }
        }
        next_frame().await;
    }
    let _ = launched;
    if args.uninstall {
        self_delete(&uninstall_dir);
    }
}
