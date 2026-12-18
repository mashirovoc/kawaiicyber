//! 曲選択のビジュアライザー用: 流れている曲の本物のスペクトラム。
//! 曲を裏でモノラルの PCM にデコードしておき、いまの再生位置の 2048 サンプルを FFT して、対数の周波数帯ごとの大きさを返す。
use crate::data::Song;
use crate::mfmedia::Pcm;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

const N: usize = 2048;

struct Cache {
    key: String,
    pcm: Option<Arc<Pcm>>,
    /// デコード中の曲のキー
    pending: Option<String>,
}

static C: Mutex<Cache> = Mutex::new(Cache { key: String::new(), pcm: None, pending: None });

/// 解析する PCM があれば返す。なければ裏でデコードを始めて None
fn source(song: &Song) -> Option<Arc<Pcm>> {
    if song.needs_mf() {
        crate::media::pcm_request(song);
        return crate::media::pcm_get(song);
    }
    let bytes = song.audio_bytes()?;
    let key = song.key();
    let mut c = C.lock().ok()?;
    if c.key == key {
        return c.pcm.clone();
    }
    if c.pending.as_deref() == Some(&key) {
        return None;
    }
    c.pending = Some(key.clone());
    drop(c);
    std::thread::spawn(move || {
        let pcm = decode(&bytes);
        if let Ok(mut c) = C.lock() {
            // 選び直されて別の曲を待っているなら捨てる
            if c.pending.as_deref() == Some(&key) {
                c.pending = None;
                c.key = key;
                c.pcm = pcm.map(Arc::new);
            }
        }
    });
    None
}

fn decode(bytes: &Arc<[u8]>) -> Option<Pcm> {
    use rodio::Source;
    let dec = rodio::Decoder::new(Cursor::new(bytes.clone())).ok()?;
    let ch = dec.channels().get() as usize;
    let rate = dec.sample_rate().get();
    let mut out: Vec<f32> = Vec::with_capacity(rate as usize * 200);
    let mut acc = 0.0f32;
    let mut k = 0usize;
    for s in dec {
        acc += s;
        k += 1;
        if k == ch {
            out.push(acc / ch as f32);
            acc = 0.0;
            k = 0;
        }
    }
    Some(Pcm { data: out, channels: 1, rate })
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (i + k, i + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// 曲内位置 pos(秒) のスペクトラムを out (0..1 の帯の数だけ) に書く。デコード待ちなどで解析できなければ false
pub fn bands(song: &Song, pos: f32, out: &mut [f32]) -> bool {
    let Some(pcm) = source(song) else { return false };
    let ch = pcm.channels.max(1) as usize;
    let at = (pos.max(0.0) * pcm.rate as f32) as usize;
    let frames = pcm.data.len() / ch;
    if at + N >= frames {
        out.iter_mut().for_each(|v| *v = 0.0);
        return true;
    }
    let mut re = vec![0.0f32; N];
    let mut im = vec![0.0f32; N];
    for i in 0..N {
        let mut s = 0.0;
        for c in 0..ch {
            s += pcm.data[(at + i) * ch + c];
        }
        let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
        re[i] = s / ch as f32 * hann;
    }
    fft(&mut re, &mut im);
    let hz = pcm.rate as f32 / N as f32;
    let (lo, hi) = (45.0f32, (pcm.rate as f32 * 0.45).min(14000.0));
    let nb = out.len();
    for (b, o) in out.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(b as f32 / nb as f32);
        let f1 = lo * (hi / lo).powf((b + 1) as f32 / nb as f32);
        let (i0, i1) = (((f0 / hz) as usize).max(1), ((f1 / hz).ceil() as usize).max(2).min(N / 2));
        let mut peak = 0.0f32;
        for i in i0..i1.max(i0 + 1).min(N / 2) {
            peak = peak.max((re[i] * re[i] + im[i] * im[i]).sqrt());
        }
        // 大きさ → dB → 0..1 (高い帯ほどエネルギーが小さいので少し持ち上げる)
        let db = 20.0 * (peak / (N as f32 * 0.25) + 1e-6).log10();
        *o = ((db + 62.0 + 10.0 * b as f32 / nb as f32) / 56.0).clamp(0.0, 1.0);
    }
    true
}
