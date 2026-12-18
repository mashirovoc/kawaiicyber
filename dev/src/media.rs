//! .kawaiicy (ZIP) の中の大きなメディア (動画・動画由来の音声) の取り出しと、PCM デコードのキャッシュ。
//! Media Foundation はファイルパスを要るので、ZIP のエントリを一時フォルダに書き出して使う。

use crate::data::Song;
use crate::mfmedia::Pcm;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

static EXTRACT_LOCK: Mutex<()> = Mutex::new(());

struct Cache {
    pcm: HashMap<String, Arc<Pcm>>,
    pending: HashSet<String>,
}

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Cache { pcm: HashMap::new(), pending: HashSet::new() }))
}

/// ZIP のエントリを一時フォルダへ取り出す (すでにあれば再利用)
pub fn extract(bundle: &PathBuf, entry: &str) -> Option<PathBuf> {
    let _g = EXTRACT_LOCK.lock().ok()?;
    let stem = bundle.file_stem()?.to_string_lossy().to_string();
    let dir = std::env::temp_dir().join("kawaiicyber-cache").join(&stem);
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join(entry);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(bundle).ok()?).ok()?;
    let mut f = zip.by_name(entry).ok()?;
    if let Ok(m) = std::fs::metadata(&out) {
        if m.len() == f.size() {
            return Some(out);
        }
    }
    let mut buf = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut buf).ok()?;
    std::fs::write(&out, buf).ok()?;
    Some(out)
}

/// デコード済み PCM があれば返す
pub fn pcm_get(song: &Song) -> Option<Arc<Pcm>> {
    cache().lock().ok()?.pcm.get(&song.key()).cloned()
}

/// PCM のデコードをバックグラウンドで始める (すでに済み / 実行中なら何もしない)
pub fn pcm_request(song: &Song) {
    let (Some(bundle), Some(entry)) = (song.bundle.clone(), song.audio_entry.clone()) else { return };
    let key = song.key();
    {
        let mut c = cache().lock().unwrap();
        if c.pcm.contains_key(&key) || c.pending.contains(&key) {
            return;
        }
        c.pending.insert(key.clone());
    }
    std::thread::spawn(move || {
        let pcm = extract(&bundle, &entry).and_then(|p| crate::mfmedia::decode_audio(&p.to_string_lossy()));
        let mut c = cache().lock().unwrap();
        c.pending.remove(&key);
        if let Some(p) = pcm {
            c.pcm.insert(key, Arc::new(p));
        }
    });
}

/// PCM を rodio のソースにする。start_s 秒から len_s 秒ぶん (len_s=None なら最後まで)
pub fn pcm_source(pcm: &Pcm, start_s: f32, len_s: Option<f32>) -> Option<rodio::buffer::SamplesBuffer> {
    let ch = pcm.channels as usize;
    let a = ((start_s * pcm.rate as f32) as usize * ch).min(pcm.data.len());
    let b = match len_s {
        Some(l) => (a + (l * pcm.rate as f32) as usize * ch).min(pcm.data.len()),
        None => pcm.data.len(),
    };
    Some(rodio::buffer::SamplesBuffer::new(std::num::NonZero::new(pcm.channels)?, std::num::NonZero::new(pcm.rate)?, pcm.data[a..b].to_vec()))
}
