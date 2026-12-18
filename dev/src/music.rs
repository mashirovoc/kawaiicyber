use crate::data::Song;
use std::io::Cursor;
use std::time::{Duration, Instant};

/// ホーム・曲選択の BGM。osu! と同じく画面をまたいで曲が続き、終わりで切らずに次の曲へ進み続ける。
/// 新しく曲を選ぶと、その曲の preview 位置から流す。プレイを途中で抜けたときは、その位置の続きから。
/// 動画由来の音声 (Opus など) は Media Foundation で PCM にしてから流す (裏でデコード)
pub struct Music {
    sink: Option<rodio::stream::MixerDeviceSink>,
    cur: Option<Cur>,
    /// PCM のデコード待ちの曲と、再生開始位置 (None なら preview 位置)
    wait: Option<(usize, Option<f32>)>,
    /// 曲が自動で (または次へ/前へで) 切り替わったときの曲。曲選択のカーソルが追従する
    auto: Option<usize>,
    /// 「再生中の曲」パネル (ツールバーの音楽ボタン) が開いているか
    pub ui_open: bool,
    /// 曲選択画面では、同じ曲をくり返す (ホームなどは次の曲へ自動で進む)
    pub loop_one: bool,
    /// 音量を変えた直後の表示用タイマー (秒)
    pub vol_show: f32,
    /// フォーカスが外れたときの音量の係数 (1.0 → 0.35 へなめらかに)
    focus_gain: f32,
}

struct Cur {
    song: usize,
    player: rodio::Player,
    start: f32,
    /// 一時停止までに再生した秒数
    base: f32,
    since: Instant,
    paused: bool,
    len: f32,
}

impl Cur {
    fn elapsed(&self) -> f32 {
        self.base + if self.paused { 0.0 } else { self.since.elapsed().as_secs_f32() }
    }
}

impl Music {
    pub fn new() -> Self {
        Music { sink: None, cur: None, wait: None, auto: None, ui_open: false, loop_one: false, vol_show: 0.0, focus_gain: 1.0 }
    }

    /// 今かけている曲 (index)
    pub fn current(&self) -> Option<usize> {
        self.cur.as_ref().map(|c| c.song)
    }

    /// かけている曲、またはデコード待ちの曲
    pub fn target(&self) -> Option<usize> {
        self.current().or(self.wait.map(|w| w.0))
    }

    pub fn is_paused(&self) -> bool {
        self.cur.as_ref().map(|c| c.paused).unwrap_or(false)
    }

    pub fn is_playing(&self) -> bool {
        self.cur.as_ref().map(|c| !c.paused).unwrap_or(false)
    }

    pub fn stop(&mut self) {
        self.cur = None; // Player を drop すると止まる
        self.wait = None;
    }

    pub fn pause(&mut self) {
        if let Some(c) = &mut self.cur {
            if !c.paused {
                c.base = c.elapsed();
                c.paused = true;
                c.player.pause();
            }
        }
    }

    pub fn resume(&mut self) {
        if let Some(c) = &mut self.cur {
            if c.paused {
                c.paused = false;
                c.since = Instant::now();
                c.player.play();
            }
        }
    }

    pub fn toggle_pause(&mut self) {
        if self.is_paused() {
            self.resume();
        } else {
            self.pause();
        }
    }

    /// 曲が勝手に (または次へ/前へで) 変わったとき、その曲を一度だけ返す
    pub fn take_auto(&mut self) -> Option<usize> {
        self.auto.take()
    }

    /// 曲 idx を流す。すでに同じ曲なら何もしない。音声のない曲 (デモ) を選んでも、いまの曲は流しっぱなし
    pub fn play(&mut self, songs: &[Song], idx: usize) {
        if self.target() == Some(idx) || !songs.get(idx).map(|s| s.has_audio()).unwrap_or(false) {
            return;
        }
        self.start(songs, idx, None);
    }

    /// 曲 idx を start 秒から流す (プレイを途中で抜けたとき)
    pub fn play_from(&mut self, songs: &[Song], idx: usize, start: f32) {
        self.start(songs, idx, Some(start.max(0.0)));
    }

    /// 次の曲 / 前の曲 (音声のある曲だけを巡回)
    pub fn skip(&mut self, songs: &[Song], dir: i32) {
        let n = songs.len() as i32;
        if n == 0 {
            return;
        }
        let from = self.target().unwrap_or(0) as i32;
        for k in 1..=n {
            let i = (from + dir * k).rem_euclid(n) as usize;
            if songs[i].has_audio() {
                // 次へ / 自動で次の曲へ進むときは、曲の最初から流す (選曲で選んだときだけプレビュー位置から)
                self.start(songs, i, Some(0.0));
                self.auto = Some(i);
                return;
            }
        }
    }

    /// 開始位置と、曲の最後までの長さ
    fn segment(song: &Song, from: Option<f32>) -> (f32, f32) {
        let total = song.end.unwrap_or(song.len_s as f32).max(10.0); // エンドマーカーがあれば、そこまでを曲の長さとして扱う
        let start = match from {
            Some(f) => f.min(total - 6.0).max(0.0),
            None => {
                if song.preview > 0.0 {
                    song.preview
                } else {
                    total * 0.3
                }
            }
        };
        (start, (total - start).max(5.0))
    }

    fn open_sink(&mut self) -> bool {
        if self.sink.is_none() {
            self.sink = rodio::DeviceSinkBuilder::open_default_sink().ok();
        }
        self.sink.is_some()
    }

    fn start(&mut self, songs: &[Song], idx: usize, from: Option<f32>) {
        self.cur = None;
        self.wait = None;
        let Some(song) = songs.get(idx) else { return };
        if std::env::var("KC_MUTE").is_ok() || !song.has_audio() {
            return;
        }
        if song.needs_mf() {
            // 動画の音声: デコード済みならすぐ、まだなら裏でデコードして待つ
            if crate::media::pcm_get(song).is_some() {
                self.start_pcm(songs, idx, from);
            } else {
                crate::media::pcm_request(song);
                self.wait = Some((idx, from));
            }
            return;
        }
        use rodio::Source;
        if !self.open_sink() {
            return;
        }
        let Some(sink) = &self.sink else { return };
        let Some(bytes) = song.audio_bytes() else { return };
        let Ok(mut dec) = rodio::Decoder::new(Cursor::new(bytes.clone())) else { return };
        let (start, len) = Self::segment(song, from);
        let _ = dec.try_seek(Duration::from_secs_f32(start));
        let player = rodio::Player::connect_new(sink.mixer());
        player.set_volume(0.0);
        player.append(dec);
        self.cur = Some(Cur { song: idx, player, start, base: 0.0, since: Instant::now(), paused: false, len });
    }

    fn start_pcm(&mut self, songs: &[Song], idx: usize, from: Option<f32>) {
        self.wait = None;
        let Some(song) = songs.get(idx) else { return };
        let Some(pcm) = crate::media::pcm_get(song) else { return };
        if !self.open_sink() {
            return;
        }
        let Some(sink) = &self.sink else { return };
        let (start, len) = Self::segment(song, from);
        let Some(src) = crate::media::pcm_source(&pcm, start, None) else { return };
        let player = rodio::Player::connect_new(sink.mixer());
        player.set_volume(0.0);
        player.append(src);
        self.cur = Some(Cur { song: idx, player, start, base: 0.0, since: Instant::now(), paused: false, len });
    }

    /// 曲内の再生位置(秒)。ビート同期の演出・進行バーに使う
    pub fn pos(&self) -> Option<f32> {
        self.cur.as_ref().map(|c| c.start + c.elapsed())
    }

    /// 毎フレーム: デコード待ちの開始、フェードイン、曲が終わったら次の曲へ (止めずに流し続ける)
    pub fn update(&mut self, songs: &[Song]) {
        if let Some((idx, from)) = self.wait {
            if songs.get(idx).map(|s| crate::media::pcm_get(s).is_some()).unwrap_or(false) {
                self.start_pcm(songs, idx, from);
            }
        }
        let Some(c) = &self.cur else { return };
        let e = c.elapsed();
        if !c.paused && (e >= c.len || (e > 2.0 && c.player.empty())) {
            if !self.loop_one && crate::settings::get().auto_next {
                self.skip(songs, 1);
            } else {
                let i = c.song;
                self.start(songs, i, None);
            }
            return;
        }
        let fin = (e / 0.8).clamp(0.0, 1.0);
        let want = if crate::settings::get().dim_unfocused && !crate::display::is_focused() { 0.35 } else { 1.0 };
        self.focus_gain += (want - self.focus_gain) * (1.0 - (-6.0 * macroquad::prelude::get_frame_time().min(0.1)).exp());
        c.player.set_volume(crate::settings::volume() * fin * self.focus_gain);
    }
}

/// 曲内位置 pos(秒) での拍の情報: (鼓動 1→0, 拍の番号)。実曲は譜面の拍位置に、デモ曲は BPM に合わせる。
/// キャラクターの跳ね・傾き(拍ごとに左右交互)に使う
pub fn beat_info(s: &Song, pos: f32, t: f64) -> (f32, i32) {
    if s.beats.is_empty() {
        let x = t * s.bpm as f64 / 60.0;
        return (crate::gfx::pulse(t, s.bpm as f64), x.floor() as i32);
    }
    let i = s.beats.partition_point(|b| *b <= pos);
    if i == 0 || i >= s.beats.len() {
        return (0.0, i as i32);
    }
    let p = (pos - s.beats[i - 1]) / (s.beats[i] - s.beats[i - 1]);
    ((1.0 - p).powi(3), i as i32)
}

/// 拍に合わせたキャラクターの動き: (縦の跳ね量 0..1, 拡大 1.0〜, 傾き ラジアン)。
/// 拍の頭でぴょんと跳ね、拍ごとに左右へ傾きが交互に入れ替わる
pub fn bounce(pulse: f32, idx: i32) -> (f32, f32, f32) {
    let dir = if idx % 2 == 0 { 1.0 } else { -1.0 };
    let tilt = dir * (0.02 + 0.05 * pulse);
    (pulse, 1.0 + 0.045 * pulse, tilt)
}

/// 音声のある曲からランダムに 1 曲選ぶ (起動時のロビーの曲)
pub fn random_audio_song(songs: &[Song]) -> Option<usize> {
    let cands: Vec<usize> = (0..songs.len()).filter(|i| songs[*i].has_audio()).collect();
    if cands.is_empty() {
        return None;
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ d.as_secs().wrapping_mul(0x9E37_79B9)).unwrap_or(0);
    Some(cands[(nanos % cands.len() as u64) as usize])
}
