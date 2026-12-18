//! ノーツを叩いたときの音: osu! の標準スキンのヒット音。
//!   タップ (D F J K): ヒット音 (レーンごとに、ほんの少しだけ音程を変える)
//!   サイド (S L)    : クラップ
//!   SPACE           : フィニッシュ
use std::sync::Arc;

struct Sample {
    ch: std::num::NonZero<u16>,
    rate: std::num::NonZero<u32>,
    data: Vec<f32>,
}

fn load_osu(bytes: &'static [u8]) -> Option<Arc<Sample>> {
    use rodio::Source;
    let dec = rodio::Decoder::builder().with_data(std::io::Cursor::new(bytes)).with_byte_len(bytes.len() as u64).with_seekable(true).with_hint("ogg").build().ok()?;
    let (ch, rate) = (dec.channels(), dec.sample_rate());
    Some(Arc::new(Sample { ch, rate, data: dec.collect() }))
}

/// 一度だけデコードして使い回す: [タップ, サイド, SPACE]
fn osu_samples() -> &'static [Option<Arc<Sample>>; 3] {
    static C: std::sync::OnceLock<[Option<Arc<Sample>>; 3]> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        [
            load_osu(include_bytes!("../assets/sfx/hit-normal-hitnormal.ogg")),
            load_osu(include_bytes!("../assets/sfx/hit-normal-hitclap.ogg")),
            load_osu(include_bytes!("../assets/sfx/hit-normal-hitfinish.ogg")),
        ]
    })
}

pub struct HitSounds {
    sink: Option<rodio::stream::MixerDeviceSink>,
}

impl HitSounds {
    pub fn new() -> Self {
        let muted = std::env::var("KC_MUTE").is_ok();
        let sink = if muted { None } else { rodio::DeviceSinkBuilder::open_default_sink().ok() };
        osu_samples();
        HitSounds { sink }
    }

    pub fn none() -> Self {
        HitSounds { sink: None }
    }

    /// kind: 0..=3 タップ / 4 サイド / 5 SPACE。vol は 0..1 (設定のヒット音量に掛ける)
    pub fn play(&self, kind: usize, vol: f32) {
        let Some(sink) = &self.sink else { return };
        let v = crate::settings::get().hit_volume as f32 / 100.0 * vol;
        if v <= 0.001 {
            return;
        }
        use rodio::Source;
        let (idx, pitch) = match kind {
            0..=3 => (0, [0.97f32, 1.0, 1.03, 1.06][kind]),
            4 => (1, 1.0),
            _ => (2, 1.0),
        };
        let Some(Some(s)) = osu_samples().get(idx) else { return };
        let player = rodio::Player::connect_new(sink.mixer());
        player.set_volume(v);
        player.append(rodio::buffer::SamplesBuffer::new(s.ch, s.rate, s.data.clone()).speed(pitch));
        player.detach();
    }

    /// レーン番号 (0=S 1..4=D F J K 5=L 6=SPACE) から音の種類を決めて鳴らす
    pub fn play_lane(&self, lane: usize, vol: f32) {
        let kind = match lane {
            1..=4 => lane - 1,
            0 | 5 => 4,
            _ => 5,
        };
        self.play(kind, vol);
    }
}

/// 開発用: 音が読めたか
pub fn selftest() {
    for (i, s) in osu_samples().iter().enumerate() {
        match s {
            Some(s) => println!("osu {}: {}ch {}Hz {} samples", i, s.ch, s.rate, s.data.len()),
            None => println!("osu {}: NG", i),
        }
    }
}
