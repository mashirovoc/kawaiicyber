//! UI の効果音 (osu! の標準スキンの音を、いい感じに割り当てて使う)。
//! 小さな ogg を埋め込み、鳴らすたびにデコードして重ねる。KC_MUTE のときは鳴らさない
use std::io::Cursor;
use std::sync::Mutex;

macro_rules! snd {
    ($($n:literal),* $(,)?) => {
        const NAMES: &[&str] = &[$($n),*];
        fn bytes(name: &str) -> Option<&'static [u8]> {
            match name {
                $($n => Some(include_bytes!(concat!("../assets/sfx/", $n, ".ogg")) as &[u8]),)*
                _ => None,
            }
        }
    };
}

snd!(
    "menu-play-click", "menu-play-hover", "menu-options-click", "menu-options-hover", "menu-back-click", "menu-back-hover",
    "back-button-click", "back-button-hover", "menu-exit-hover", "menu-freeplay-click", "menu-freeplay-hover",
    "menu-charts-click", "menu-charts-hover", "menu-direct-click", "check-on", "check-off", "click-short", "click-short-confirm",
    "click-close", "key-movement", "key-confirm", "key-press-1", "key-press-2", "key-press-3", "key-press-4", "key-delete",
    "select-difficulty", "select-expand", "sliderbar", "count1s", "count2s", "count3s", "combobreak", "applause",
    "pause-hover", "pause-back-click", "pause-continue-click", "pause-retry-click", "menuclick", "menuhit",
    "metronomehigh", "metronomelow", "sectionpass",
);

/// デコード済みの効果音 (名前 -> チャンネル数, サンプルレート, PCM)
static CACHE: std::sync::LazyLock<Mutex<std::collections::HashMap<&'static str, (std::num::NonZero<u16>, std::num::NonZero<u32>, std::sync::Arc<Vec<f32>>)>>> = std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
static SINK: Mutex<Option<rodio::stream::MixerDeviceSink>> = Mutex::new(None);
/// 同じ音を短い間に何度も鳴らさないための記録 (名前, 時刻)
static LAST: Mutex<Vec<(&'static str, std::time::Instant)>> = Mutex::new(Vec::new());

/// 効果音を鳴らす。vol は 0..1 (全体の音量設定に掛ける)
fn dec(b: &'static [u8]) -> Result<rodio::Decoder<Cursor<&'static [u8]>>, rodio::decoder::DecoderError> {
    rodio::Decoder::builder().with_data(Cursor::new(b)).with_byte_len(b.len() as u64).with_seekable(true).with_hint("ogg").build()
}

/// 効果音を鳴らす。vol は 0..1 (全体の音量設定に掛ける)
pub fn play_v(name: &'static str, vol: f32) {
    if std::env::var("KC_MUTE").is_ok() {
        return;
    }
    let Some(b) = bytes(name) else { return };
    // 同じ音は 40ms 以内に重ねない (ホバーの連打など)
    {
        let mut last = LAST.lock().unwrap();
        let now = std::time::Instant::now();
        if let Some(e) = last.iter_mut().find(|e| e.0 == name) {
            if now.duration_since(e.1).as_millis() < 40 {
                return;
            }
            e.1 = now;
        } else {
            last.push((name, now));
        }
    }
    let mut g = SINK.lock().unwrap();
    if g.is_none() {
        *g = rodio::DeviceSinkBuilder::open_default_sink().ok();
    }
    let Some(sink) = g.as_ref() else { return };
    // デコードは、初めて鳴らすときの 1 回だけ (そのあとは、PCM をそのまま使う)
    let (ch, rate, data) = {
        let mut c = CACHE.lock().unwrap();
        if !c.contains_key(name) {
            let Ok(d) = dec(b) else { return };
            use rodio::Source;
            let (ch, rate) = (d.channels(), d.sample_rate());
            let v: Vec<f32> = d.collect();
            c.insert(name, (ch, rate, std::sync::Arc::new(v)));
        }
        let e = c.get(name).unwrap();
        (e.0, e.1, e.2.clone())
    };
    let p = rodio::Player::connect_new(sink.mixer());
    p.set_volume((crate::settings::sfx_volume() * vol).min(1.0));
    p.append(rodio::buffer::SamplesBuffer::new(ch, rate, (*data).clone()));
    p.detach();
}

pub fn play(name: &'static str) {
    play_v(name, 0.7);
}

/// 開発用: 埋め込んだ全部の音がデコードできるか (KC_SFXTEST=1 で起動時に表示)
pub fn selftest() {
    let mut bad = 0;
    for n in NAMES {
        let r = bytes(n).map(|b| dec(b).map(|_| ()).map_err(|e| format!("{e:?}")));
        if let Some(Err(e)) = &r { println!("{n}: {e}"); }
        let ok = matches!(r, Some(Ok(_)));
        if !ok {
            bad += 1;
            println!("sfx NG: {}", n);
        }
    }
    println!("sfx: {} / {} ok", NAMES.len() - bad, NAMES.len());
}
