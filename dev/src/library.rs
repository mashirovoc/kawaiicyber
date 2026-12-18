//! 譜面 (.kawaiicy) の取り込みと削除。
//! 取り込み: ファイル選択 / ドラッグ&ドロップ / .kawaiicy を開いて起動 → scores/<曲名>.kawaiicy へコピーする。
//! 削除: Windows のごみ箱へ移す (あとで元に戻せる)。
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static MESSAGE: Mutex<Option<String>> = Mutex::new(None);

/// 画面に出す知らせを残しておく (画面を作り直したあと、Select が拾って表示する)
pub fn set_message(m: impl Into<String>) {
    *MESSAGE.lock().unwrap() = Some(m.into());
}

pub fn take_message() -> Option<String> {
    MESSAGE.lock().unwrap().take()
}

fn safe_name(s: &str) -> String {
    let bad = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    let t: String = s.chars().map(|c| if bad.contains(&c) { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() { "imported".to_string() } else { t }
}

/// scores フォルダ (なければ作る)
fn score_root() -> PathBuf {
    crate::data::score_dir().unwrap_or_else(|| {
        let p = PathBuf::from("scores");
        let _ = std::fs::create_dir_all(&p);
        p
    })
}

/// .kawaiicy を scores/ へ取り込む。戻り値は取り込んだファイルの場所
pub fn import(src: &Path) -> Result<PathBuf, String> {
    let ext = src.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
    // osu! の譜面 (.osz / zip) は、.kawaiicy に変換してから取り込む
    if ext == "osz" || ext == "zip" {
        let tmp = std::env::temp_dir().join(format!("kawaiicyber_osz_{}", std::process::id()));
        let c = crate::osz::convert(src, None, Some(&tmp));
        if std::env::var("KC_LIB_DEBUG").is_ok() {
            eprintln!("osz convert: {:?}", c);
        }
        let r = c.and_then(|(p, _)| import(&p));
        let _ = std::fs::remove_dir_all(&tmp);
        return r;
    }
    if ext != "kawaiicy" {
        return Err("kawaiicy ファイルではありません".into());
    }
    // 中身が読めるか確かめる (壊れたファイルを入れない)
    let song = crate::data::check_kawaiicy(src).ok_or("譜面として読めませんでした")?;
    let stem = safe_name(src.file_stem().and_then(|s| s.to_str()).unwrap_or(&song.title));
    let root = score_root();
    // すでに同じ場所にあるファイルは、そのまま使う
    if let (Ok(a), Some(b)) = (src.canonicalize(), root.canonicalize().ok()) {
        if a.starts_with(&b) {
            return Ok(src.to_path_buf());
        }
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let mut dest = root.join(format!("{}.kawaiicy", stem));
    let mut n = 2;
    while dest.exists() {
        dest = root.join(format!("{}_{}.kawaiicy", stem, n));
        n += 1;
    }
    std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// ファイル選択ダイアログで取り込む譜面を選ぶ
pub fn pick_dialog() -> Option<Vec<PathBuf>> {
    let files = crate::display::with_window_out_of_the_way(|| {
        rfd::FileDialog::new().set_title("取り込む譜面 (.kawaiicy) を選んでください").add_filter("譜面", &["kawaiicy", "osz", "zip"]).pick_files()
    })?;
    Some(files)
}

/// 取り込みの作業 (裏のスレッド)
enum Job {
    Idle,
    Running,
    Done(bool, Option<(usize, PathBuf)>),
}
static JOB: std::sync::Mutex<Job> = std::sync::Mutex::new(Job::Idle);

/// 取り込みを裏で始める (変換やコピーで画面が止まらないように)。edit は、終わったあと編集用の選曲に戻るか
pub fn start_import(files: Vec<PathBuf>, edit: bool) {
    {
        let mut j = JOB.lock().unwrap();
        if matches!(*j, Job::Running) {
            return;
        }
        *j = Job::Running;
    }
    std::thread::spawn(move || {
        let r = import_many(&files);
        *JOB.lock().unwrap() = Job::Done(edit, r);
    });
}

/// 取り込み中か
pub fn importing() -> bool {
    matches!(*JOB.lock().unwrap(), Job::Running)
}

/// 終わっていれば結果を 1 度だけ返す: (edit, 取り込めた最後の場所)
pub fn poll_import() -> Option<(bool, Option<(usize, PathBuf)>)> {
    let mut j = JOB.lock().unwrap();
    if let Job::Done(..) = *j {
        if let Job::Done(e, r) = std::mem::replace(&mut *j, Job::Idle) {
            return Some((e, r));
        }
    }
    None
}

/// 複数のファイルを取り込む。成功した数と最後の場所。結果はメッセージに残す
pub fn import_many(files: &[PathBuf]) -> Option<(usize, PathBuf)> {
    let mut ok = 0;
    let mut last = None;
    let mut errs = Vec::new();
    for f in files {
        match import(f) {
            Ok(p) => {
                ok += 1;
                last = Some(p);
            }
            Err(e) => errs.push(format!("{}: {}", f.file_name().and_then(|n| n.to_str()).unwrap_or("?"), e)),
        }
    }
    if std::env::var("KC_LIB_DEBUG").is_ok() {
        eprintln!("import: ok={} errs={:?}", ok, errs);
    }
    // 取り込めなかった譜面があれば、アラートで知らせる (テスト実行中は出さない)
    if !errs.is_empty() && std::env::var("KC_SHOT").is_err() {
        alert("取り込めない譜面があります", &errs.join("
"));
    }
    if ok > 0 {
        set_message(if errs.is_empty() { format!("{} 曲を取り込みました", ok) } else { format!("{} 曲を取り込みました (失敗 {}: {})", ok, errs.len(), errs[0]) });
        last.map(|p| (ok, p))
    } else {
        set_message(errs.first().cloned().unwrap_or_else(|| "取り込めませんでした".into()));
        None
    }
}

/// メッセージボックスのアラート (閉じるまで待つ)
pub fn alert(title: &str, text: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK, MB_TOPMOST};
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let m: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    crate::display::with_window_out_of_the_way(|| unsafe {
        MessageBoxW(None, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONWARNING | MB_TOPMOST);
    });
}

/// ごみ箱へ移す (Windows)
fn recycle(path: &Path) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
    let abs = path.canonicalize().map_err(|e| e.to_string())?;
    let mut s = abs.to_string_lossy().to_string();
    if let Some(r) = s.strip_prefix("\\\\?\\") {
        s = r.to_string();
    }
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    wide.push(0);
    wide.push(0); // 二重のヌルで終わる
    if std::env::var("KC_LIB_DEBUG").is_ok() {
        eprintln!("recycle path: {:?} len {}", s, wide.len());
    }
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0) as u16,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(format!("ごみ箱へ移せませんでした (コード {})", r));
    }
    Ok(())
}

/// 曲の .kawaiicy (と .bak) をごみ箱へ移す。曲ごとのフォルダ (古い置き方) に入っていて空になったら、フォルダも消す
pub fn delete(bundle: &Path) -> Result<(), String> {
    recycle(bundle)?;
    let bak = bundle.with_extension("kawaiicy.bak");
    if bak.exists() {
        let _ = recycle(&bak);
    }
    if let Some(dir) = bundle.parent().filter(|d| d.file_name().and_then(|n| n.to_str()) != Some("scores")) {
        if std::fs::read_dir(dir).map(|mut r| r.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(dir);
        }
    }
    Ok(())
}

/// 開発用 (KC_LIB_TEST=1): 小さな .kawaiicy を作って、取り込み → 読み直し → ごみ箱へ、を試す
pub fn selftest() {
    use std::io::Write;
    let base = std::env::temp_dir().join("kc_lib_test");
    let _ = std::fs::remove_dir_all(&base);
    let score = base.join("scores");
    std::fs::create_dir_all(&score).unwrap();
    // この関数の間だけ、scores フォルダを差し替える
    unsafe { std::env::set_var("KC_SCORE_DIR", &score) };
    let src = base.join("テスト曲.kawaiicy");
    {
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&src).unwrap());
        zw.start_file("chart.txt", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        zw.write_all(b"kawaiicy 1\ntitle Test Song\nartist tester\ncharter me\nbpm 120\n\n[Normal]\nlevel 3\n1000 D\n2000 F\n").unwrap();
        zw.finish().unwrap();
    }
    println!("import: {:?}", import(&src));
    println!("import again (duplicate name): {:?}", import(&src));
    println!("import non-kawaiicy: {:?}", import(&base.join("x.txt")));
    let songs = crate::data::songs();
    println!("songs in score: {}", songs.iter().filter(|s| s.bundle.is_some()).count());
    if let Some(s) = songs.iter().find(|s| s.bundle.is_some()) {
        let b = s.bundle.clone().unwrap();
        println!("delete {:?}: {:?}", b.file_name(), delete(&b));
        println!("exists after delete: {} , folder exists: {}", b.exists(), b.parent().map(|p| p.exists()).unwrap_or(false));
    }
    let plain = base.join("plain.txt");
    let _ = std::fs::write(&plain, "x");
    println!("recycle plain txt: {:?}", recycle(&plain));
    println!("recycle ascii kawaiicy: {:?}", { let a = base.join("a.kawaiicy"); let _ = std::fs::write(&a, "x"); recycle(&a) });
    let _ = std::fs::remove_dir_all(&base);
}
