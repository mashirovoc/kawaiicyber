//! 新曲の追加: 音声・動画ファイルを選んで、空の譜面 (NORMAL) 入りの .kawaiicy を作る。
//! 作ったあとはエディタで、BPM・開始点 (TAP など) を合わせてノーツを置いていく。

use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};

/// ファイル選択ダイアログ。キャンセルなら None
pub fn pick_media() -> Option<PathBuf> {
    // ボーダーレス / 全画面でもダイアログが前に出るよう、選ぶ間だけゲームのウィンドウを最小化する
    crate::display::with_window_out_of_the_way(pick_media_inner)
}

fn pick_media_inner() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("新曲にする音声または動画ファイルを選んでください")
        .add_filter("音声・動画", &["mp3", "wav", "ogg", "flac", "m4a", "mp4", "webm", "mkv", "mov"])
        .pick_file()
}

/// 曲の長さ (秒)。mp3 などは rodio、動画などは Media Foundation で測る
fn media_length(path: &Path) -> Option<f32> {
    use rodio::Source;
    let ext = path.extension()?.to_str()?.to_lowercase();
    if ["mp3", "wav", "ogg", "flac"].contains(&ext.as_str()) {
        let dec = rodio::Decoder::new(BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
        if let Some(d) = dec.total_duration() {
            return Some(d.as_secs_f32());
        }
        // 長さが分からない形式は、最後まで数える
        let (ch, rate) = (dec.channels().get() as f32, dec.sample_rate().get() as f32);
        return Some(dec.count() as f32 / ch / rate);
    }
    let pcm = crate::mfmedia::decode_audio(&path.to_string_lossy())?;
    Some(pcm.data.len() as f32 / pcm.channels as f32 / pcm.rate as f32)
}

/// ファイル名に使えない文字を置き換える
fn safe_name(s: &str) -> String {
    let bad = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    let t: String = s.chars().map(|c| if bad.contains(&c) { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() { "新曲".to_string() } else { t }
}

/// media から新曲の .kawaiicy を作る。戻り値は作ったファイルの場所
pub fn create(media: &Path) -> Result<PathBuf, String> {
    let stem = media.file_stem().and_then(|s| s.to_str()).unwrap_or("新曲").to_string();
    let title = safe_name(&stem);
    let media_name = media.file_name().and_then(|s| s.to_str()).ok_or("ファイル名を読めません")?.to_string();
    let ext = media.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let is_video = ["mp4", "webm", "mkv", "mov", "m4v"].contains(&ext.as_str());
    let length = media_length(media).ok_or("音声の長さを読み取れませんでした (対応していない形式かもしれません)")?;

    // 保存先: scores/<曲名>.kawaiicy (同名があれば _2, _3 …)
    let root = crate::data::score_dir().unwrap_or_else(|| PathBuf::from("scores"));
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let mut out = root.join(format!("{}.kawaiicy", title));
    let mut n = 2;
    while out.exists() {
        out = root.join(format!("{}_{}.kawaiicy", title, n));
        n += 1;
    }

    // カバー画像: 元ファイルと同じフォルダの最初の画像
    let cover: Option<PathBuf> = media.parent().and_then(|d| {
        let mut imgs: Vec<PathBuf> = std::fs::read_dir(d)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()).map(|e| ["png", "jpg", "jpeg"].contains(&e.to_lowercase().as_str())).unwrap_or(false))
            .collect();
        imgs.sort();
        imgs.into_iter().next()
    });
    let cover_name = cover.as_ref().map(|c| format!("cover.{}", c.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase()));

    // chart.txt: BPM 120 の仮の拍。あとでエディタの TAP / BPM / 開始点で合わせる
    let mut t = String::new();
    t.push_str("kawaiicy 1\n");
    t.push_str(&format!("title {}\n", stem));
    t.push_str("artist Unknown\n");
    t.push_str(&format!("audio {}\n", media_name));
    if is_video {
        t.push_str(&format!("video {}\n", media_name));
    }
    if let Some(c) = &cover_name {
        t.push_str(&format!("cover {}\n", c));
    }
    t.push_str("bpm 120.000\noffset_ms 0\n");
    t.push_str(&format!("length_s {:.1}\n", length));
    t.push_str(&format!("preview_ms {:.0}\n", length * 0.3 * 1000.0));
    t.push_str("charter kawaiicyber-editor\nbeats_ms");
    let mut b = 0.0f32;
    while b <= length {
        t.push_str(&format!(" {:.0}", b * 1000.0));
        b += 0.5;
    }
    t.push_str("\n\n# 形式: <時刻ms> <レーン> [長押しの長さms]\n[Normal]\nlevel 5\n");

    let file = std::fs::File::create(&out).map_err(|e| e.to_string())?;
    let mut zw = zip::ZipWriter::new(file);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zw.start_file("chart.txt", opt).map_err(|e| e.to_string())?;
    zw.write_all(t.as_bytes()).map_err(|e| e.to_string())?;
    zw.start_file(media_name.as_str(), opt).map_err(|e| e.to_string())?;
    zw.write_all(&std::fs::read(media).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if let (Some(c), Some(name)) = (&cover, &cover_name) {
        zw.start_file(name.as_str(), opt).map_err(|e| e.to_string())?;
        zw.write_all(&std::fs::read(c).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    zw.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

