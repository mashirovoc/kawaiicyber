use macroquad::prelude::Texture2D;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Diff {
    pub name: &'static str,
    pub level: u8,
    pub notes: u32,
    pub color: u32,
    /// この難易度のベストスコア (記録がなければ 0)
    pub best: u32,
}

/// 譜面ノーツ: lane 0..=5 = S D F J K L, 6 = SPACE。dur > 0 ならロングノーツ (長押しの長さ・秒)
#[derive(Clone, Copy)]
pub struct ChartNote {
    pub t: f32,
    pub lane: u8,
    pub dur: f32,
}

pub struct Song {
    pub title: String,
    pub artist: String,
    pub charter: String,
    pub bpm: u32,
    pub len_s: u32,
    pub color: u32,
    pub diffs: Vec<Diff>,
    /// .kawaiicy (ZIP) の場所と、その中の音声・動画のエントリ名 (大きいものは使うときに取り出す)
    pub bundle: Option<PathBuf>,
    pub audio_entry: Option<String>,
    pub video_entry: Option<String>,
    /// mp3/ogg/wav/flac はそのまま持つ (rodio で再生)。動画などの音声は Media Foundation で PCM にする
    pub audio: Option<Arc<[u8]>>,
    pub cover: Option<Texture2D>,
    /// ZIP の中のカバー画像の名前 (大きい背景用の画像を、あとで読むときに使う)
    pub cover_entry: Option<String>,
    /// ファイルの大きさと更新時刻から作った印。再読み込みのとき、変わっていない曲は読み直さない
    pub stamp: u64,
    /// 曲選択・ホームで流すプレビューの開始位置(秒)
    pub preview: f32,
    /// エンドマーカー (秒): 曲の余韻が長いとき、ここで曲を終える。None なら曲の最後まで
    pub end: Option<f32>,
    /// 譜面ファイルのヘッダの BPM (小数) と 1 拍目の時刻(秒)。エディタが初期値として使う
    pub bpm_exact: f32,
    pub offset: f32,
    pub beats: Vec<f32>,
    pub charts: Vec<Vec<ChartNote>>,
}

impl Song {
    /// 音声が Media Foundation 経由 (動画の音声など) か
    pub fn needs_mf(&self) -> bool {
        self.audio.is_none() && self.audio_entry.is_some() && self.bundle.is_some() && !self.lazy_audio()
    }
    /// ZIP の中の mp3 / ogg / wav / flac (使うときに取り出す)
    pub fn lazy_audio(&self) -> bool {
        self.audio.is_none() && self.bundle.is_some() && self.audio_entry.as_ref().map(|n| { let n = n.to_lowercase(); [".mp3", ".ogg", ".wav", ".flac"].iter().any(|e| n.ends_with(e)) }).unwrap_or(false)
    }
    pub fn has_audio(&self) -> bool {
        self.audio.is_some() || self.lazy_audio() || self.needs_mf()
    }
    /// 再生用の音声データ。ZIP の中のものは、初めて使うときに取り出して、直近の 4 曲ぶんだけ覚えておく
    pub fn audio_bytes(&self) -> Option<Arc<[u8]>> {
        if let Some(a) = &self.audio {
            return Some(a.clone());
        }
        if !self.lazy_audio() {
            return None;
        }
        static CACHE: std::sync::Mutex<Vec<(PathBuf, Arc<[u8]>)>> = std::sync::Mutex::new(Vec::new());
        let bundle = self.bundle.as_ref()?;
        {
            let c = CACHE.lock().ok()?;
            if let Some(e) = c.iter().find(|e| &e.0 == bundle) {
                return Some(e.1.clone());
            }
        }
        let mut z = zip::ZipArchive::new(std::fs::File::open(bundle).ok()?).ok()?;
        let mut buf = Vec::new();
        z.by_name(self.audio_entry.as_ref()?).ok()?.read_to_end(&mut buf).ok()?;
        let a: Arc<[u8]> = buf.into();
        let mut c = CACHE.lock().ok()?;
        c.retain(|e| &e.0 != bundle);
        c.push((bundle.clone(), a.clone()));
        if c.len() > 4 {
            c.remove(0);
        }
        Some(a)
    }
    pub fn has_video(&self) -> bool {
        self.video_entry.is_some() && self.bundle.is_some()
    }
    /// キャッシュなどで曲を識別するキー
    pub fn key(&self) -> String {
        format!("{}|{}", self.bundle.as_ref().map(|b| b.display().to_string()).unwrap_or_default(), self.audio_entry.clone().unwrap_or_default())
    }
}

fn lane_of(tok: &str) -> Option<u8> {
    Some(match tok {
        "S" => 0,
        "D" => 1,
        "F" => 2,
        "J" => 3,
        "K" => 4,
        "L" => 5,
        "SPACE" => 6,
        _ => return None,
    })
}

/// カバー画像をデコードして GPU テクスチャにする (長辺 1024 まで縮小)
fn decode_cover(bytes: &[u8]) -> Option<image::RgbaImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    // 曲に埋め込まれた小さなサムネ (数十px) は使わない: 背景はデフォルトにする
    if img.width().min(img.height()) < 300 {
        return None;
    }
    let (w, h) = img.dimensions();
    let img = if w.max(h) > 1024 {
        let s = 1024.0 / w.max(h) as f32;
        image::imageops::resize(&img, (w as f32 * s) as u32, (h as f32 * s) as u32, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Some(img)
}

/// 画像をテクスチャにする (GL を使うので、メインのスレッドで)
fn upload_cover(img: &image::RgbaImage) -> Texture2D {
    let (w, h) = img.dimensions();
    let tex = Texture2D::from_rgba8(w as u16, h as u16, img.as_raw());
    tex.set_filter(macroquad::prelude::FilterMode::Linear);
    tex
}

/// .kawaiicy を読む
///
/// 形式: ZIP (chart.txt + 音声または動画 + カバー画像)。互換のため、プレーンテキストの
/// .kawaiicy (音声は同じフォルダ) も読める。ZIP は譜面とカバーだけ先に読み、大きい
/// 音声・動画は再生するときに取り出す。
pub fn load_kawaiicy(path: &Path) -> Option<Song> {
    let (mut s, img) = load_parts(path, true)?;
    s.cover = img.as_ref().map(upload_cover);
    Some(s)
}

/// 譜面として読めるかだけ確かめる (カバー画像は読まない。取り込みのときの検査用)
pub fn check_kawaiicy(path: &Path) -> Option<Song> {
    load_parts(path, false).map(|r| r.0)
}

/// 読み込みの本体。カバー画像はデコードだけして返す (別スレッドで並べて読めるように)
fn load_parts(path: &Path, want_cover: bool) -> Option<(Song, Option<image::RgbaImage>)> {
    let dir = path.parent()?;
    let mut head = [0u8; 2];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    // .kawaiicy は ZIP だけ (古いテキスト形式は、もう読まない)
    let is_zip = &head == b"PK";
    if !is_zip {
        return None;
    }

    let mut zip = if is_zip { Some(zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?) } else { None };
    let text = match zip.as_mut() {
        Some(z) => {
            let mut t = String::new();
            z.by_name("chart.txt").ok()?.read_to_string(&mut t).ok()?;
            t
        }
        None => std::fs::read_to_string(path).ok()?,
    };

    let (mut audio_name, mut video_name, mut cover_name) = (None::<String>, None::<String>, None::<String>);
    let mut preview = 0.0f32;
    let mut offset_ms: Option<f32> = None;
    let mut end_ms: Option<f32> = None;
    let (mut title, mut artist, mut charter) = (String::new(), String::from("-"), String::from("-"));
    let (mut bpm, mut length) = (120.0f32, 0.0f32);
    let mut beats = Vec::new();
    let mut charts: Vec<(String, u8, Vec<ChartNote>)> = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("kawaiicy ") {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            charts.push((name.to_uppercase(), 5, Vec::new()));
            continue;
        }
        if let Some(cur) = charts.last_mut() {
            let mut it = line.split_whitespace();
            let (a, b, c) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next());
            if a == "level" {
                cur.1 = b.parse().unwrap_or(5);
            } else if let (Ok(ms), Some(lane)) = (a.parse::<f32>(), lane_of(b)) {
                // 3 列目があればロングノーツ (長さ ms)
                let dur = c.and_then(|c| c.parse::<f32>().ok()).unwrap_or(0.0) / 1000.0;
                cur.2.push(ChartNote { t: ms / 1000.0, lane, dur: if lane == 6 { 0.0 } else { dur } });
            }
            continue;
        }
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match key {
            "title" => title = rest.into(),
            "artist" => artist = rest.into(),
            "charter" => charter = rest.into(),
            "audio" => audio_name = Some(rest.to_string()),
            "video" => video_name = Some(rest.to_string()),
            "cover" => cover_name = Some(rest.to_string()),
            "preview_ms" => preview = rest.parse::<f32>().unwrap_or(0.0) / 1000.0,
            "end_ms" => end_ms = rest.parse::<f32>().ok(),
            "offset_ms" => offset_ms = rest.parse::<f32>().ok(),
            "bpm" => bpm = rest.parse().unwrap_or(120.0),
            "length_s" => length = rest.parse().unwrap_or(0.0),
            "beats_ms" => beats = rest.split_whitespace().filter_map(|x| x.parse::<f32>().ok()).map(|x| x / 1000.0).collect(),
            _ => {}
        }
    }
    if charts.is_empty() {
        return None;
    }

    // 音声: rodio で読める形式は先に読み込む。それ以外 (動画の音声など) は Media Foundation で後から
    let rodio_ext = |n: &str| [".mp3", ".ogg", ".wav", ".flac"].iter().any(|e| n.to_lowercase().ends_with(e));
    let read_entry = |zip: &mut Option<zip::ZipArchive<std::fs::File>>, name: &str| -> Option<Vec<u8>> {
        match zip.as_mut() {
            Some(z) => {
                let mut buf = Vec::new();
                z.by_name(name).ok()?.read_to_end(&mut buf).ok()?;
                Some(buf)
            }
            None => std::fs::read(dir.join(name)).ok(),
        }
    };
    let mut audio: Option<Arc<[u8]>> = None;
    if let Some(n) = &audio_name {
        // ZIP の曲は、音声を再生するときに取り出す (起動時に全部の曲の音声を読まない)。ZIP でない古い形式だけ、ここで読む
        if rodio_ext(n) && zip.is_none() {
            audio = read_entry(&mut zip, n).map(|v| v.into());
        }
    }
    // 一覧用の小さい画像 (サムネイル)。キャッシュがあれば、元の画像を読まずに済む
    let stamp = file_stamp(path);
    let cover = if want_cover { cover_name.as_ref().and_then(|n| thumb_cached(path, stamp, n, &mut zip)) } else { None };

    let mut diffs = Vec::new();
    let mut ch = Vec::new();
    for (name, level, mut notes) in charts {
        notes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        let (n, color) = match name.as_str() {
            "EASY" => ("EASY", 0x7ee8c0),
            "NORMAL" => ("NORMAL", 0x6ccbf6),
            "HYPER" => ("HYPER", 0xf783ac),
            _ => ("EXTRA", 0xb79cff),
        };
        diffs.push(Diff { name: n, level, notes: notes.len() as u32, color, best: 0 });
        ch.push(notes);
    }
    let song = Song {
        title,
        artist,
        charter,
        bpm: bpm.round() as u32,
        len_s: length.round() as u32,
        color: 0xb79cff,
        diffs,

        bundle: if is_zip { Some(path.to_path_buf()) } else { None },
        audio_entry: audio_name,
        video_entry: video_name,
        audio,
        cover: None,
        cover_entry: cover_name.clone(),
        stamp: file_stamp(path),
        preview,
        end: end_ms.map(|m| m / 1000.0),
        bpm_exact: bpm,
        offset: offset_ms.map(|m| m / 1000.0).unwrap_or_else(|| beats.first().cloned().unwrap_or(0.0)),
        beats,
        charts: ch,
    };
    Some((song, cover))
}

pub fn score_dir() -> Option<PathBuf> {
    // 開発用: KC_SCORE_DIR で譜面フォルダの場所を差し替える (自動テストでユーザーのフォルダを汚さないため)
    if let Ok(d) = std::env::var("KC_SCORE_DIR") {
        return Some(PathBuf::from(d));
    }
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf()))?;
        // 開発中 (exe が dev/target/release にある): Cargo.toml のあるフォルダ (dev/) の scores
        if let Some(home) = exe_dir.ancestors().take(5).find(|d| d.join("Cargo.toml").is_file()) {
            let dir = home.join("scores");
            return writable_dir(&dir).then_some(dir);
        }
        // インストールした版: どの入れ方でも、ユーザーごとの %LOCALAPPDATA%\kawaiicyber\scores
        // (更新・再インストール・アンインストールに巻き込まれない。Program Files に入れても書き込める)
        let user = PathBuf::from(std::env::var("LOCALAPPDATA").ok()?).join("kawaiicyber").join("scores");
        writable_dir(&user).then_some(user)
    })
    .clone()
}

/// フォルダを作って、実際に書き込めるか確かめる
fn writable_dir(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-test");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

pub fn songs() -> Vec<Song> {
    songs_reload(Vec::new())
}

/// 曲を読み直す。ファイルが変わっていない曲は、前に読んだものをそのまま使う (取り込みのたびに全部読み直さない)
pub fn songs_reload(old: Vec<Song>) -> Vec<Song> {
    let t0 = std::time::Instant::now();
    let v = songs_inner(old);
    if std::env::var("KC_PROF").is_ok() {
        eprintln!("[prof] songs() {} 曲 {:.0} ms", v.len(), t0.elapsed().as_secs_f32() * 1000.0);
    }
    v
}

fn songs_inner(old: Vec<Song>) -> Vec<Song> {
    let mut old: std::collections::HashMap<PathBuf, Song> = old.into_iter().filter(|s| s.stamp != 0).filter_map(|s| s.bundle.clone().map(|b| (b, s))).collect();
    // scores/<曲>.kawaiicy を集める (1 つ下のフォルダの中も見る)
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(dir) = score_dir() {
        if let Ok(rd) = std::fs::read_dir(dir) {
            let entries: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            let mut flat: Vec<PathBuf> = entries.iter().filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("kawaiicy")).cloned().collect();
            flat.sort();
            paths.extend(flat);
            let mut dirs: Vec<PathBuf> = entries.into_iter().filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs {
                if let Ok(files) = std::fs::read_dir(&d) {
                    for f in files.filter_map(|e| e.ok()).map(|e| e.path()) {
                        if f.extension().and_then(|e| e.to_str()) == Some("kawaiicy") {
                            paths.push(f);
                        }
                    }
                }
            }
        }
    }
    // 読み込みとカバー画像のデコードは、曲ごとに別スレッドで並べて行う (テクスチャ化だけ、このスレッドで)
    // 変わっていない曲は使い回す。残りだけ読む
    let mut kept: Vec<(usize, Song)> = Vec::new();
    let mut todo: Vec<(usize, PathBuf)> = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        match old.remove(p) {
            Some(s) if s.stamp == file_stamp(p) => kept.push((i, s)),
            _ => todo.push((i, p.clone())),
        }
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<(usize, Song, Option<image::RgbaImage>)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads.min(todo.len().max(1)) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((idx, p)) = todo.get(i) else { break };
                    if let Some((s, img)) = load_parts(p, true) {
                        results.lock().unwrap().push((*idx, s, img));
                    }
                }
            });
        }
    });
    let mut all = results.into_inner().unwrap();
    let mut out: Vec<(usize, Song)> = all
        .drain(..)
        .map(|(i, mut s, img)| {
            s.cover = img.as_ref().map(upload_cover);
            (i, s)
        })
        .collect();
    out.extend(kept);
    out.sort_by_key(|r| r.0);
    if !out.is_empty() {
        let used: Vec<String> = out.iter().filter_map(|(_, s)| s.bundle.as_ref().map(|b| cache_key(b, s.stamp))).collect();
        clean_cache(&used);
    }
    out.into_iter().map(|r| r.1).collect()
}

/// ファイルの大きさと更新時刻から作る印 (0 は「印なし」)
fn file_stamp(p: &Path) -> u64 {
    let Ok(m) = std::fs::metadata(p) else { return 0 };
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as u64).unwrap_or(1);
    (t ^ m.len().wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1
}

pub fn fmt_len(s: u32) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

/// 編集した譜面を .kawaiicy (ZIP) に書き戻す。chart.txt だけ差し替え、音声・動画・カバーはそのままコピーする。
/// 初回だけ元ファイルを .bak に退避する
pub fn save_all(song: &Song, diffs: &[(String, u8)], charts: &[Vec<ChartNote>], timing: Option<(f32, f32, Vec<f32>)>, meta: Option<&Meta>) -> Result<(), String> {
    use std::io::Write;
    let bundle = song.bundle.as_ref().ok_or("ZIP 形式の .kawaiicy だけ保存できます")?;
    let mut zin = zip::ZipArchive::new(std::fs::File::open(bundle).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;

    // 元の chart.txt のヘッダ部 (最初の [..] より前) を引き継ぐ
    let mut old = String::new();
    zin.by_name("chart.txt").map_err(|e| e.to_string())?.read_to_string(&mut old).map_err(|e| e.to_string())?;
    let mut text = String::new();
    for line in old.lines() {
        if line.trim_start().starts_with('[') {
            break;
        }
        // タイミング (BPM・1拍目・拍の位置) を編集した場合は、元の行を捨てて後で書き直す
        let t = line.trim_start();
        if meta.is_some() && ["title ", "artist ", "charter ", "preview_ms ", "end_ms "].iter().any(|k| t.starts_with(k)) {
            continue;
        }
        if timing.is_some() && (t.starts_with("bpm ") || t.starts_with("offset_ms ") || t.starts_with("beats_ms")) {
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    // 曲名・アーティスト・譜面作者・プレビュー位置・エンドマーカー (編集した場合)
    if let Some(m) = meta {
        text.push_str(&format!("title {}
artist {}
charter {}
preview_ms {:.0}
", m.title, m.artist, m.charter, m.preview * 1000.0));
        if let Some(e) = m.end {
            text.push_str(&format!("end_ms {:.0}
", e * 1000.0));
        }
    }
    if let Some((bpm, offset, beats)) = &timing {
        text.push_str(&format!("bpm {:.3}\noffset_ms {:.1}\nbeats_ms", bpm, offset * 1000.0));
        for b in beats {
            text.push_str(&format!(" {:.1}", b * 1000.0));
        }
        text.push_str("\n\n");
    }
    let lane_name = ["S", "D", "F", "J", "K", "L", "SPACE"];
    for (i, (dname, dlevel)) in diffs.iter().enumerate() {
        let list: &[ChartNote] = charts.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
        let mut name = dname.to_lowercase();
        name[..1].make_ascii_uppercase();
        text.push_str(&format!("[{}]
level {}
", name, dlevel));
        for n in list {
            let l = lane_name[(n.lane as usize).min(6)];
            if n.dur > 0.0 {
                text.push_str(&format!("{:.0} {} {:.0}\n", n.t * 1000.0, l, n.dur * 1000.0));
            } else {
                text.push_str(&format!("{:.0} {}\n", n.t * 1000.0, l));
            }
        }
    }

    // 退避してから、一時ファイルへ書いて入れ替える
    let bak = bundle.with_extension("kawaiicy.bak");
    if !bak.exists() {
        std::fs::copy(bundle, &bak).map_err(|e| e.to_string())?;
    }
    let tmp = bundle.with_extension("kawaiicy.tmp");
    {
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&tmp).map_err(|e| e.to_string())?);
        for i in 0..zin.len() {
            let f = zin.by_index_raw(i).map_err(|e| e.to_string())?;
            if f.name().map(|n| n == "chart.txt").unwrap_or(false) {
                continue;
            }
            zw.raw_copy_file(f).map_err(|e| e.to_string())?;
        }
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zw.start_file("chart.txt", opt).map_err(|e| e.to_string())?;
        zw.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        zw.finish().map_err(|e| e.to_string())?;
    }
    drop(zin);
    std::fs::rename(&tmp, bundle).map_err(|e| e.to_string())?;
    Ok(())
}

/// 1 つの難易度の譜面だけを差し替えて保存する (ほかの難易度は読み込み済みの内容のまま)
pub fn save_chart(song: &Song, diff: usize, notes: &[ChartNote], timing: Option<(f32, f32, Vec<f32>)>) -> Result<(), String> {
    let diffs: Vec<(String, u8)> = song.diffs.iter().map(|d| (d.name.to_string(), d.level)).collect();
    let charts: Vec<Vec<ChartNote>> = (0..song.diffs.len())
        .map(|i| if i == diff { notes.to_vec() } else { song.charts.get(i).cloned().unwrap_or_default() })
        .collect();
    save_all(song, &diffs, &charts, timing, None)
}

/// エディタで編集できる曲の情報 (ヘッダに書き戻す)
#[derive(Clone)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub charter: String,
    /// 曲選択・ホームで流すプレビューの開始位置 (秒)
    pub preview: f32,
    /// エンドマーカー (秒)
    pub end: Option<f32>,
}

// ---------------------------------------------------------------- ベストスコアの記録
fn scores_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var("APPDATA").ok()?).join("kawaiicyber").join("scores.txt"))
}

/// 記録用の曲の識別名: .kawaiicy のファイル名 (曲名を直しても記録が残るように)。デモ曲はタイトル
fn song_id(s: &Song) -> String {
    s.bundle.as_ref().and_then(|b| b.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| s.title.clone())
}

fn read_scores() -> Vec<(String, String, u32)> {
    let Some(p) = scores_path() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(p) else { return Vec::new() };
    text.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            Some((it.next()?.to_string(), it.next()?.to_string(), it.next()?.trim().parse().ok()?))
        })
        .collect()
}

/// 保存済みのベストスコアを各難易度へ読み込む (実曲だけ。デモ曲は見本の値のまま)
pub fn load_bests(songs: &mut [Song]) {
    let all = read_scores();
    for s in songs.iter_mut().filter(|s| s.bundle.is_some()) {
        let id = song_id(s);
        for d in s.diffs.iter_mut() {
            d.best = all.iter().filter(|(i, n, _)| *i == id && n == d.name).map(|(_, _, sc)| *sc).max().unwrap_or(0);
        }
    }
}

/// スコアを記録する。ベストを更新したら true と、更新前のベストを返す
pub fn record_best(song: &Song, diff: usize, score: u32) -> (bool, u32) {
    let id = song_id(song);
    let name = song.diffs.get(diff).map(|d| d.name).unwrap_or("NORMAL");
    let mut all = read_scores();
    let before = all.iter().find(|(i, n, _)| *i == id && n == name).map(|(_, _, s)| *s).unwrap_or(0);
    if score <= before {
        return (false, before);
    }
    all.retain(|(i, n, _)| !(*i == id && n == name));
    all.push((id, name.to_string(), score));
    if let Some(p) = scores_path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let text: String = all.iter().map(|(i, n, s)| format!("{}\t{}\t{}\n", i, n, s)).collect();
        let _ = std::fs::write(p, text);
    }
    (true, before)
}

/// スコアからランク
pub fn rank_of(score: u32) -> &'static str {
    match score {
        990_000.. => "SSS",
        970_000.. => "SS",
        950_000.. => "S",
        925_000.. => "AAA",
        900_000.. => "AA",
        850_000.. => "A",
        750_000.. => "B",
        _ => "C",
    }
}

/// .kawaiicy のカバー画像を差し替える (背景・曲選択のジャケットに使われる)。短辺 300px 未満は使われないので断る。
/// 戻り値は入れたファイル名
pub fn set_cover(bundle: &Path, image: &Path) -> Result<String, String> {
    use std::io::Write;
    let bytes = std::fs::read(image).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|_| "画像として読めません (png / jpg を選んでください)".to_string())?;
    if img.width().min(img.height()) < 300 {
        return Err("小さすぎます (短辺 300px 以上の画像にしてください)".into());
    }
    let ext = image.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
    let entry = format!("cover.{}", if ["png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) { ext } else { "png".to_string() });

    let mut zin = zip::ZipArchive::new(std::fs::File::open(bundle).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut old = String::new();
    zin.by_name("chart.txt").map_err(|e| e.to_string())?.read_to_string(&mut old).map_err(|e| e.to_string())?;
    // 古いカバーの行を消し、ヘッダ (最初の [..] より前) の最後に新しい行を足す
    let mut old_cover = None::<String>;
    let mut text = String::new();
    let mut put = false;
    for line in old.lines() {
        let t = line.trim_start();
        if t.starts_with("cover ") {
            old_cover = Some(t["cover ".len()..].trim().to_string());
            continue;
        }
        if t.starts_with('[') && !put {
            text.push_str(&format!("cover {}\n", entry));
            put = true;
        }
        text.push_str(line);
        text.push('\n');
    }
    if !put {
        text.push_str(&format!("cover {}\n", entry));
    }

    let bak = bundle.with_extension("kawaiicy.bak");
    if !bak.exists() {
        std::fs::copy(bundle, &bak).map_err(|e| e.to_string())?;
    }
    let tmp = bundle.with_extension("kawaiicy.tmp");
    {
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&tmp).map_err(|e| e.to_string())?);
        for i in 0..zin.len() {
            let f = zin.by_index_raw(i).map_err(|e| e.to_string())?;
            let name = f.name().map(|n| n.to_string()).unwrap_or_default();
            if name == "chart.txt" || name == entry || Some(&name) == old_cover.as_ref() {
                continue;
            }
            zw.raw_copy_file(f).map_err(|e| e.to_string())?;
        }
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zw.start_file("chart.txt", opt).map_err(|e| e.to_string())?;
        zw.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        zw.start_file(entry.as_str(), opt).map_err(|e| e.to_string())?;
        zw.write_all(&bytes).map_err(|e| e.to_string())?;
        zw.finish().map_err(|e| e.to_string())?;
    }
    drop(zin);
    std::fs::rename(&tmp, bundle).map_err(|e| e.to_string())?;
    Ok(entry)
}

// ---------------------------------------------------------------------------------------------
// カバー画像のキャッシュ: 一覧用の小さい画像 (サムネイル) と、背景用の大きい画像を、scores/.cache に残す。
// 起動のときは、サムネイルだけ読む。背景用は、曲を選んだときに、別のスレッドで読む。

/// キャッシュを置くフォルダ (scores/.cache)
fn cache_dir() -> Option<PathBuf> {
    let d = score_dir()?.join(".cache");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// 曲のファイルの場所と更新印から作るキャッシュの名前 (ファイルが変わると名前も変わる)
fn cache_key(path: &Path, stamp: u64) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{:016x}{:016x}", h, stamp)
}

fn read_zip_entry(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// サムネイル (長辺 640px まで) を返す。キャッシュがなければ、元の画像から作って、背景用の画像と一緒に保存する
fn thumb_cached(path: &Path, stamp: u64, entry: &str, zip: &mut Option<zip::ZipArchive<std::fs::File>>) -> Option<image::RgbaImage> {
    let dir = cache_dir();
    let key = cache_key(path, stamp);
    if let Some(d) = &dir {
        if d.join(format!("{}.none", key)).exists() {
            return None;
        }
        if let Ok(i) = image::open(d.join(format!("{}.t.png", key))) {
            return Some(i.to_rgba8());
        }
    }
    let bytes = read_zip_entry(zip.as_mut()?, entry)?;
    let Some(full) = decode_cover(&bytes) else {
        if let Some(d) = &dir {
            let _ = std::fs::write(d.join(format!("{}.none", key)), b"");
        }
        return None;
    };
    let (w, h) = full.dimensions();
    let thumb = if w.max(h) > 640 {
        let s = 640.0 / w.max(h) as f32;
        image::imageops::resize(&full, ((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1), image::imageops::FilterType::Triangle)
    } else {
        full.clone()
    };
    if let Some(d) = &dir {
        let _ = thumb.save(d.join(format!("{}.t.png", key)));
        let _ = image::DynamicImage::ImageRgba8(full).to_rgb8().save(d.join(format!("{}.f.jpg", key)));
    }
    Some(thumb)
}

/// 背景用の大きい画像を読む (別スレッドから呼ぶ)
fn load_full_image(bundle: &Path, stamp: u64, entry: &str) -> Option<image::RgbaImage> {
    let dir = cache_dir();
    let key = cache_key(bundle, stamp);
    if let Some(d) = &dir {
        if let Ok(i) = image::open(d.join(format!("{}.f.jpg", key))) {
            return Some(i.to_rgba8());
        }
    }
    let mut z = zip::ZipArchive::new(std::fs::File::open(bundle).ok()?).ok()?;
    let full = decode_cover(&read_zip_entry(&mut z, entry)?)?;
    if let Some(d) = &dir {
        let _ = image::DynamicImage::ImageRgba8(full.clone()).to_rgb8().save(d.join(format!("{}.f.jpg", key)));
    }
    Some(full)
}

struct FullCovers {
    /// 読めた背景用のテクスチャ (新しい順。4 枚まで)
    tex: Vec<(String, Texture2D)>,
    pending: std::collections::HashSet<String>,
    done: Vec<(String, Option<image::RgbaImage>)>,
}

static FULL: std::sync::LazyLock<std::sync::Mutex<FullCovers>> = std::sync::LazyLock::new(|| std::sync::Mutex::new(FullCovers { tex: Vec::new(), pending: std::collections::HashSet::new(), done: Vec::new() }));

/// 背景・ジャケット用の大きい画像。まだ読めていなければ、読み込みを裏で始めて、サムネイルを返す
pub fn cover_full(song: &Song) -> Option<Texture2D> {
    let (Some(bundle), Some(entry)) = (song.bundle.clone(), song.cover_entry.clone()) else { return song.cover.clone() };
    let key = song.key();
    let mut f = FULL.lock().ok()?;
    // 裏で読めた画像を、ここ (メインのスレッド) でテクスチャにする
    for (k, img) in std::mem::take(&mut f.done) {
        f.pending.remove(&k);
        if let Some(img) = img {
            f.tex.insert(0, (k, upload_cover(&img)));
            f.tex.truncate(4);
        }
    }
    if let Some(i) = f.tex.iter().position(|(k, _)| *k == key) {
        let t = f.tex.remove(i);
        let tex = t.1.clone();
        f.tex.insert(0, t);
        return Some(tex);
    }
    if !f.pending.contains(&key) {
        f.pending.insert(key.clone());
        let stamp = song.stamp;
        std::thread::spawn(move || {
            let img = load_full_image(&bundle, stamp, &entry);
            if let Ok(mut f) = FULL.lock() {
                f.done.push((key, img));
            }
        });
    }
    song.cover.clone()
}

/// 使われていないキャッシュを消す (曲を消した・変えたあとの残り)
fn clean_cache(used: &[String]) {
    let Some(d) = cache_dir() else { return };
    let Ok(rd) = std::fs::read_dir(d) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !used.iter().any(|k| name.starts_with(k.as_str())) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
