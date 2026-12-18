//! Windows Media Foundation で、動画 (VP9 / H.264 …) と音声 (Opus / AAC …) をデコードする。
//! Windows 標準のコーデック (VP9 拡張 / Web メディア拡張) を使うので外部ツール(ffmpeg 等)は不要。
//! ゲーム本体と charter の両方から `#[path]` で読み込む。

use std::sync::mpsc::SyncSender;
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

fn init() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).is_ok()
    }
}

fn open_reader(path: &str) -> Option<IMFSourceReader> {
    if !init() {
        return None;
    }
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2).ok()?;
        let attrs = attrs?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).ok()?;
        MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs).ok()
    }
}

/// デコード済みの PCM (f32 インターリーブ)
pub struct Pcm {
    pub data: Vec<f32>,
    pub channels: u16,
    pub rate: u32,
}

/// ファイルの音声トラックを丸ごと f32 PCM にデコードする
pub fn decode_audio(path: &str) -> Option<Pcm> {
    let reader = open_reader(path)?;
    unsafe {
        let sid = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok()?;
        reader.SetStreamSelection(sid, true).ok()?;
        let mt = MFCreateMediaType().ok()?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
        mt.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float).ok()?;
        reader.SetCurrentMediaType(sid, None, &mt).ok()?;
        let cur = reader.GetCurrentMediaType(sid).ok()?;
        let channels = cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).ok()? as u16;
        let rate = cur.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).ok()?;
        let mut data: Vec<f32> = Vec::new();
        loop {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            reader.ReadSample(sid, 0, None, Some(&mut flags), None, Some(&mut sample)).ok()?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            if let Some(s) = sample {
                let buf = s.ConvertToContiguousBuffer().ok()?;
                let mut p: *mut u8 = std::ptr::null_mut();
                let mut len = 0u32;
                buf.Lock(&mut p, None, Some(&mut len)).ok()?;
                let n = len as usize / 4;
                data.extend_from_slice(std::slice::from_raw_parts(p as *const f32, n));
                buf.Unlock().ok()?;
            }
        }
        Some(Pcm { data, channels, rate })
    }
}

pub struct VideoFrame {
    pub pts: f32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// 動画を先頭から順にデコードして tx へ送る (呼び出しスレッド専用)。
/// 横 1280 を超える場合は縦横 1/2 に縮小して送る。tx が閉じたら終了
pub fn stream_video(path: &str, tx: SyncSender<VideoFrame>, max_w: u32) -> bool {
    let Some(reader) = open_reader(path) else { return false };
    unsafe {
        let sid = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        if reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).is_err() || reader.SetStreamSelection(sid, true).is_err() {
            return false;
        }
        let Ok(mt) = MFCreateMediaType() else { return false };
        let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
        let _ = mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
        if reader.SetCurrentMediaType(sid, None, &mt).is_err() {
            return false;
        }
        let Ok(cur) = reader.GetCurrentMediaType(sid) else { return false };
        let Ok(size) = cur.GetUINT64(&MF_MT_FRAME_SIZE) else { return false };
        let (w, h) = ((size >> 32) as u32, (size & 0xffff_ffff) as u32);
        let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
        let step = ((w + max_w - 1) / max_w).max(1);
        let (ow, oh) = (w / step, h / step);
        loop {
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            if reader.ReadSample(sid, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)).is_err() {
                return false;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return true;
            }
            let Some(s) = sample else { continue };
            let Ok(buf) = s.ConvertToContiguousBuffer() else { continue };
            let mut p: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            if buf.Lock(&mut p, None, Some(&mut len)).is_err() {
                continue;
            }
            let src = std::slice::from_raw_parts(p, len as usize);
            let mut out = vec![255u8; (ow * oh * 4) as usize];
            let abs_stride = stride.unsigned_abs() as usize;
            for y in 0..oh as usize {
                // 負のストライド = 下から上の並び
                let sy = y * step as usize;
                let row = if stride < 0 { h as usize - 1 - sy } else { sy };
                let base = row * abs_stride;
                for x in 0..ow as usize {
                    let i = base + x * step as usize * 4;
                    if i + 3 >= src.len() {
                        break;
                    }
                    let o = (y * ow as usize + x) * 4;
                    out[o] = src[i + 2]; // BGRX → RGBA
                    out[o + 1] = src[i + 1];
                    out[o + 2] = src[i];
                }
            }
            let _ = buf.Unlock();
            if tx.send(VideoFrame { pts: ts as f32 / 1.0e7, w: ow, h: oh, rgba: out }).is_err() {
                return true;
            }
        }
    }
}
