//! エディタ用の再生装置: 再生・一時停止・シーク・速度変更・クリック音。
//! シークのたびに Player を作り直す (どの音声形式でも確実に動く)

use crate::data::Song;
use crate::mfmedia::Pcm;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

enum Src {
    Bytes(Arc<[u8]>),
    Pcm(Arc<Pcm>),
    /// 動画の音声をデコード中
    Waiting,
    /// 音声なし (デモ曲): 時計だけ進む
    None,
}

pub struct Transport {
    sink: Option<rodio::stream::MixerDeviceSink>,
    player: Option<rodio::Player>,
    src: Src,
    pub playing: bool,
    pos0: f32,
    t0: Instant,
    pub speed: f32,
    pub length: f32,
}

impl Transport {
    pub fn new(song: &Song) -> Self {
        let muted = std::env::var("KC_MUTE").is_ok();
        let sink = if muted { None } else { rodio::DeviceSinkBuilder::open_default_sink().ok() };
        let src = if let Some(b) = song.audio_bytes() {
            Src::Bytes(b)
        } else if song.needs_mf() {
            crate::media::pcm_request(song);
            Src::Waiting
        } else {
            Src::None
        };
        Transport { sink, player: None, src, playing: false, pos0: 0.0, t0: Instant::now(), speed: 1.0, length: song.len_s as f32 }
    }

    /// 動画の音声のデコードが終わるまで false
    pub fn ready(&mut self, song: &Song) -> bool {
        if let Src::Waiting = self.src {
            if let Some(p) = crate::media::pcm_get(song) {
                self.src = Src::Pcm(p);
            } else {
                return false;
            }
        }
        true
    }

    /// 自動テスト用: 再生中の扱いにして、時刻を直接決める
    pub fn pos0_for_test(&mut self, playing: bool) {
        self.playing = playing;
    }

    pub fn set_pos_for_test(&mut self, p: f32) {
        self.pos0 = p;
        self.t0 = Instant::now();
    }

    pub fn pos(&self) -> f32 {
        if self.playing {
            (self.pos0 + self.t0.elapsed().as_secs_f32() * self.speed).min(self.length.max(1.0))
        } else {
            self.pos0
        }
    }

    fn build(&mut self, from: f32) {
        self.player = None;
        let Some(sink) = &self.sink else { return };
        let player = rodio::Player::connect_new(sink.mixer());
        player.set_volume(crate::settings::volume());
        player.set_speed(self.speed);
        match &self.src {
            Src::Bytes(b) => {
                use rodio::Source;
                let Ok(mut dec) = rodio::Decoder::new(Cursor::new(b.clone())) else { return };
                let _ = dec.try_seek(Duration::from_secs_f32(from.max(0.0)));
                player.append(dec);
            }
            Src::Pcm(p) => {
                let Some(s) = crate::media::pcm_source(p, from.max(0.0), None) else { return };
                player.append(s);
            }
            _ => return,
        }
        self.player = Some(player);
    }

    pub fn play(&mut self) {
        if self.playing {
            return;
        }
        let p = self.pos0;
        self.build(p);
        self.t0 = Instant::now();
        self.playing = true;
    }

    pub fn pause(&mut self) {
        if !self.playing {
            return;
        }
        self.pos0 = self.pos();
        self.playing = false;
        self.player = None;
    }

    pub fn toggle(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&mut self, p: f32) {
        let p = p.clamp(0.0, self.length.max(1.0));
        self.pos0 = p;
        if self.playing {
            self.build(p);
            self.t0 = Instant::now();
        }
    }

    pub fn set_speed(&mut self, s: f32) {
        let cur = self.pos();
        self.speed = s;
        if self.playing {
            self.pos0 = cur;
            self.build(cur);
            self.t0 = Instant::now();
        }
    }

    /// ノーツを通過したときのクリック音。freq でレーンごとに音程を変える
    pub fn click(&mut self, freq: f32, vol: f32) {
        let Some(sink) = &self.sink else { return };
        let rate = 44100u32;
        let n = (rate as f32 * 0.06) as usize;
        let data: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (t * freq * std::f32::consts::TAU).sin() * (1.0 - i as f32 / n as f32).powi(2) * vol * crate::settings::volume()
            })
            .collect();
        let p = rodio::Player::connect_new(sink.mixer());
        p.append(rodio::buffer::SamplesBuffer::new(std::num::NonZero::new(1u16).unwrap(), std::num::NonZero::new(rate).unwrap(), data));
        p.detach();
    }
}
