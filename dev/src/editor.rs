//! 譜面エディタ。同じ譜面データを 2 通りで編集できる:
//!   3D: 実際のプレイ画面。再生・停止・コマ送りしながら、キー (S D F J K L / SPACE) で入力。録音(R)もできる
//!   2D: 縦スクロールのタイムライン。クリック / ドラッグ(ロング) / 右クリック(削除) / Shift+ドラッグ(範囲選択)
//! Tab で切り替え。Ctrl+S で .kawaiicy に保存 (初回は .bak に退避)。
//! タイミング: BPM・スタート点(1拍目)・再生速度・メトロノームを右のパネルで調整できる。

use crate::data::*;
use crate::gfx::*;
use crate::play::Play;
use crate::transport::Transport;
use crate::Go;
use macroquad::prelude::*;
use std::collections::HashSet;

const DIVS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
const SPEEDS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5];
const LABELS: [&str; 7] = ["S", "D", "F", "J", "K", "L", "SPACE"];
const LANE_COLOR: [u32; 7] = [NYELLOW, CYAN, NPINK, NPINK, CYAN, NYELLOW, 0x3ee88a];
const CLICK_HZ: [f32; 7] = [620.0, 880.0, 990.0, 1110.0, 1250.0, 700.0, 300.0];
const PRE: usize = 64; // グリッドの先頭に足した拍の数 (曲の頭より前も編集できるように)

type Key = (u8, i32);
fn key_of(n: &ChartNote) -> Key {
    (n.lane, (n.t * 1000.0).round() as i32)
}

pub struct Editor {
    song: usize,
    diff: usize,
    /// 難易度の一覧 (名前, レベル) と、各難易度の譜面 (編集中のものは notes に出していて、切り替えるときに戻す)
    diffs: Vec<(String, u8)>,
    charts: Vec<Vec<ChartNote>>,
    /// 「新曲を追加」ボタンが押された
    /// 曲情報 (曲名・アーティスト・譜面作者・プレビュー/エンドマーカー) の編集パネル
    info_open: bool,
    /// 曲情報パネルの「カバー画像を選ぶ」が押された (次のフレームで、曲のファイルへ書く)
    cover_req: bool,
    /// 直前に設定したカバー画像の名前
    cover_name: String,
    field: Option<usize>,
    meta: Meta,
    /// 編集の回数。Esc の確認は「最後に確認を出したあと、さらに編集したか」で出し直す
    edits: u32,
    confirm_at: Option<u32>,
    bs_t: f32,
    /// 保存の段階: 1 = 「保存しています」を画面に出す / 2 = 実際に保存する (重いので、表示してから処理する)
    saving: u8,
    notes: Vec<ChartNote>,
    undo: Vec<Vec<ChartNote>>,
    redo: Vec<Vec<ChartNote>>,
    tr: Transport,
    view: Play,
    mode3d: bool,
    div_i: usize,
    pps: f32,
    rec: bool,
    clicks: bool,
    dirty: bool,
    saved_any: bool,
    msg: String,
    msg_t: f32,
    grid: Vec<f32>,
    drag: Option<(u8, f32)>,
    down_at: [Option<f32>; 7],
    last_pos: f32,
    rep: [f32; 4],
    intro: f32,
    scrub: bool,
    // ---- タイミング
    bpm: f32,
    /// 1拍目の時刻 (スタート点・秒)
    first: f32,
    /// BPM/スタート点を編集した (true なら等間隔グリッド、false なら曲データの拍をそのまま使う)
    custom: bool,
    metro: bool,
    btn: Option<(u32, f32)>,
    /// 叩いて合わせる (TAP): (時刻, 拍番号)
    taps: Vec<(f32, i32)>,
    tap_playing: bool,
    // ---- 選択 (2D)
    sel: HashSet<Key>,
    rb: Option<(f32, f32)>,
    clip: Vec<ChartNote>,
}

impl Editor {
    /// Discord のアクティビティ用: 編集中の曲
    pub fn song_index(&self) -> usize {
        self.song
    }

    pub fn new(song: usize, diff: usize, songs: &[Song]) -> Option<Editor> {
        let s = songs.get(song)?;
        s.bundle.as_ref()?; // デモ曲は保存先がないので編集不可
        let diff = diff.min(s.diffs.len().saturating_sub(1));
        let notes = s.charts.get(diff).cloned().unwrap_or_default();
        let mut tr = Transport::new(s);
        if let Some(p) = std::env::var("KC_SEEK").ok().and_then(|v| v.parse::<f32>().ok()) {
            tr.seek(p);
        }
        // 譜面ファイルに保存された BPM と 1 拍目 (開始点) をそのまま使う。前回の編集がそのまま出る
        let (bpm, first) = (((s.bpm_exact * 100.0).round() / 100.0).clamp(40.0, 300.0), s.offset);
        Some(Editor {
            song,
            diff,
            diffs: s.diffs.iter().map(|d| (d.name.to_string(), d.level)).collect(),
            charts: s.charts.clone(),
            info_open: std::env::var("KC_INFO").is_ok(),
            cover_req: false,
            cover_name: String::new(),
            field: None,
            meta: Meta { title: s.title.clone(), artist: s.artist.clone(), charter: s.charter.clone(), preview: if s.preview > 0.0 { s.preview } else { s.len_s as f32 * 0.3 }, end: s.end },
            edits: 0,
            confirm_at: None,
            bs_t: 0.0,
            saving: 0,
            notes,
            undo: Vec::new(),
            redo: Vec::new(),
            tr,
            view: Play::for_editor(song, diff, songs),
            mode3d: std::env::var("KC_2D").is_err(),
            div_i: 3,
            pps: 260.0,
            rec: false,
            clicks: true,
            dirty: false,
            saved_any: false,
            msg: String::new(),
            msg_t: 0.0,
            grid: build_grid(s),
            drag: None,
            down_at: [None; 7],
            last_pos: 0.0,
            rep: [0.0; 4],
            intro: 0.0,
            scrub: false,
            bpm,
            first,
            custom: false,
            metro: false,
            btn: None,
            taps: Vec::new(),
            tap_playing: true,
            sel: HashSet::new(),
            rb: None,
            clip: Vec::new(),
        })
    }

    // ------------------------------------------------------------ グリッド
    fn div(&self) -> u32 {
        DIVS[self.div_i]
    }

    /// 時刻 t を (拍番号, 拍内の分割位置) にする
    fn locate(&self, t: f32) -> (usize, i32) {
        let n = self.grid.len();
        let i = self.grid.partition_point(|b| *b <= t).saturating_sub(1).min(n - 2);
        let (b0, b1) = (self.grid[i], self.grid[i + 1]);
        let k = ((t - b0) / (b1 - b0) * self.div() as f32).round() as i32;
        (i, k)
    }

    fn grid_time(&self, i: usize, k: i32) -> f32 {
        let d = self.div() as i32;
        let mut i = i as i32;
        let mut k = k;
        while k < 0 {
            i -= 1;
            k += d;
        }
        while k >= d {
            i += 1;
            k -= d;
        }
        let i = i.clamp(0, self.grid.len() as i32 - 2) as usize;
        let (b0, b1) = (self.grid[i], self.grid[i + 1]);
        b0 + (b1 - b0) * k as f32 / d as f32
    }

    fn snap(&self, t: f32) -> f32 {
        let (i, k) = self.locate(t);
        self.grid_time(i, k)
    }

    fn step(&self, t: f32, dir: i32) -> f32 {
        let (i, k) = self.locate(t);
        self.grid_time(i, k + dir)
    }

    fn beat_step(&self, t: f32, dir: i32) -> f32 {
        let (i, _) = self.locate(t);
        let j = (i as i32 + dir).clamp(0, self.grid.len() as i32 - 2) as usize;
        self.grid[j]
    }

    /// 位置 pos での拍の鼓動 (1→0) と拍の番号 (キャラクターの跳ね・メトロノーム用)
    fn beat_here(&self, pos: f32) -> (f32, i32) {
        let i = self.grid.partition_point(|b| *b <= pos);
        if i == 0 || i >= self.grid.len() {
            return (0.0, 0);
        }
        let p = (pos - self.grid[i - 1]) / (self.grid[i] - self.grid[i - 1]);
        ((1.0 - p).powi(3), i as i32 - PRE as i32)
    }

    // ------------------------------------------------------------ タイミング編集
    /// 等間隔のグリッド (BPM とスタート点から) を作り直す
    fn rebuild_grid(&mut self) {
        self.edits += 1;
        self.custom = true;
        self.dirty = true;
        let iv = 60.0 / self.bpm;
        let len = self.tr.length;
        let n_after = (((len - self.first) / iv).max(0.0) as usize) + PRE;
        self.grid = (0..PRE + n_after).map(|k| self.first + (k as f32 - PRE as f32) * iv).collect();
        let g: Vec<f32> = self.grid.iter().cloned().filter(|t| *t >= -1.0 && *t <= len + 1.0).collect();
        self.view.set_beats(Some(g));
    }

    fn set_bpm(&mut self, b: f32) {
        self.bpm = (b * 100.0).round() / 100.0;
        self.bpm = self.bpm.clamp(40.0, 300.0);
        self.rebuild_grid();
    }

    fn set_first(&mut self, t: f32) {
        self.first = (t * 1000.0).round() / 1000.0;
        self.rebuild_grid();
    }

    /// BPM と 1 拍目を同時に決める (グリッドの作り直しは 1 回)
    fn apply_timing(&mut self, bpm: f32, first: f32) {
        self.bpm = ((bpm * 100.0).round() / 100.0).clamp(40.0, 300.0);
        self.first = (first * 1000.0).round() / 1000.0;
        self.rebuild_grid();
    }

    fn set_speed_idx(&mut self, delta: i32) {
        let cur = SPEEDS.iter().position(|s| (s - self.tr.speed).abs() < 0.01).unwrap_or(3) as i32;
        let ni = (cur + delta).clamp(0, SPEEDS.len() as i32 - 1) as usize;
        self.tr.set_speed(SPEEDS[ni]);
    }

    // ------------------------------------------------------------ 編集操作
    fn push_undo(&mut self) {
        self.edits += 1;
        self.undo.push(self.notes.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    fn find(&self, lane: u8, t: f32) -> Option<usize> {
        self.notes.iter().position(|n| n.lane == lane && (n.t - t).abs() < 0.02)
    }

    fn insert(&mut self, n: ChartNote) {
        let i = self.notes.partition_point(|x| x.t <= n.t);
        self.notes.insert(i, n);
    }

    /// 同じレーン・同じ時刻にあれば消し、なければ置く
    fn toggle(&mut self, lane: u8, t: f32) {
        self.push_undo();
        if let Some(i) = self.find(lane, t) {
            self.notes.remove(i);
        } else {
            self.insert(ChartNote { t, lane, dur: 0.0 });
        }
    }

    fn put_hold(&mut self, lane: u8, t: f32, dur: f32) {
        self.push_undo();
        if let Some(i) = self.find(lane, t) {
            self.notes.remove(i);
        }
        self.insert(ChartNote { t, lane, dur: if lane == 6 { 0.0 } else { dur } });
    }

    /// ロングの長さを 1 グリッドぶん増減 ([ ] キー)
    fn nudge_hold(&mut self, pos: f32, dir: i32) {
        let t0 = self.snap(pos);
        let idx: Vec<usize> = (0..self.notes.len()).filter(|&i| (self.notes[i].t - t0).abs() < 0.02 && self.notes[i].lane != 6).collect();
        if idx.is_empty() {
            return;
        }
        self.push_undo();
        for i in idx {
            let n = self.notes[i];
            let end = self.step(n.t + n.dur, dir);
            let d = end - n.t;
            self.notes[i].dur = if d < (self.step(n.t, 1) - n.t) * 0.5 { 0.0 } else { d };
        }
    }

    fn delete_at(&mut self, pos: f32) {
        let t0 = self.snap(pos);
        if self.notes.iter().any(|n| (n.t - t0).abs() < 0.02) {
            self.push_undo();
            self.notes.retain(|n| (n.t - t0).abs() >= 0.02);
        }
    }

    // ---- 選択
    fn delete_selected(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        self.push_undo();
        let sel = std::mem::take(&mut self.sel);
        let before = self.notes.len();
        self.notes.retain(|n| !sel.contains(&key_of(n)));
        let removed = before - self.notes.len();
        self.toast(&format!("{} ノーツを削除しました", removed));
    }

    fn copy_selected(&mut self) {
        let mut v: Vec<ChartNote> = self.notes.iter().filter(|n| self.sel.contains(&key_of(n))).cloned().collect();
        if v.is_empty() {
            return;
        }
        let base = v.iter().map(|n| n.t).fold(f32::MAX, f32::min);
        for n in v.iter_mut() {
            n.t -= base;
        }
        self.clip = v;
        self.toast(&format!("{} ノーツをコピーしました", self.clip.len()));
    }

    /// 再生位置 (グリッドにそろえた位置) に貼り付ける
    fn paste(&mut self, pos: f32) {
        if self.clip.is_empty() {
            return;
        }
        self.push_undo();
        let base = self.snap(pos);
        self.sel.clear();
        let clip = self.clip.clone();
        for n in clip {
            let nn = ChartNote { t: base + n.t, lane: n.lane, dur: n.dur };
            if let Some(i) = self.find(nn.lane, nn.t) {
                self.notes.remove(i);
            }
            self.sel.insert(key_of(&nn));
            self.insert(nn);
        }
        self.toast(&format!("{} ノーツを貼り付けました", self.clip.len()));
    }

    fn toast(&mut self, s: &str) {
        self.msg = s.to_string();
        self.msg_t = 2.5;
    }

    fn save(&mut self, songs: &[Song]) {
        let timing = if self.custom {
            let len = self.tr.length;
            // 1 拍目より前の拍は書かない (読み直したときに 1 拍目が開始点とずれないように)
            let first = self.first;
            let beats: Vec<f32> = self.grid.iter().cloned().filter(|t| *t >= first - 0.001 && *t <= len + 0.5).collect();
            Some((self.bpm, self.first, beats))
        } else {
            None
        };
        let mut all = self.charts.clone();
        all[self.diff] = self.notes.clone();
        match save_all(&songs[self.song], &self.diffs, &all, timing, Some(&self.meta)) {
            Ok(()) => {
                self.dirty = false;
                self.saved_any = true;
                self.toast(&format!("保存しました ({} ノーツ)  元ファイルは .bak に退避済み", self.notes.len()));
            }
            Err(e) => self.toast(&format!("保存に失敗: {}", e)),
        }
    }

    fn seek(&mut self, p: f32) {
        self.tr.seek(p.clamp(0.0, self.tr.length));
    }

    fn press_lane(&mut self, lane: usize, pos: f32) {
        self.view.press_flash(lane);
        if self.clicks {
            self.tr.click(CLICK_HZ[lane], 0.35);
        }
        if self.tr.playing {
            if self.rec {
                let t = self.snap(pos);
                if self.find(lane as u8, t).is_none() {
                    self.push_undo();
                    self.insert(ChartNote { t, lane: lane as u8, dur: 0.0 });
                }
                self.down_at[lane] = Some(t);
            }
        } else {
            let t = self.snap(pos);
            self.toggle(lane as u8, t);
        }
    }

    fn release_lane(&mut self, lane: usize, pos: f32) {
        // 録音中に長く押していたらロングにする
        if let Some(t0) = self.down_at[lane].take() {
            let end = self.snap(pos);
            if lane != 6 && end - t0 > 0.28 {
                if let Some(i) = self.find(lane as u8, t0) {
                    self.notes[i].dur = end - t0;
                }
            }
        }
    }

    // ------------------------------------------------------------ メイン
    pub fn frame(&mut self, dt: f32, t: f64, songs: &[Song]) -> Option<Go> {
        let (w, h) = (screen_width(), screen_height());
        let u = h / 720.0;
        let s = &songs[self.song];
        // カバー画像を選ぶ (ファイル選択のあと、曲のファイルへ書き込む)
        if self.cover_req {
            self.cover_req = false;
            if let Some(bundle) = s.bundle.clone() {
                let pick = crate::display::with_window_out_of_the_way(|| rfd::FileDialog::new().set_title("カバー画像を選んでください").add_filter("画像", &["png", "jpg", "jpeg", "webp"]).pick_file());
                if let Some(p) = pick {
                    match crate::data::set_cover(&bundle, &p) {
                        Ok(n) => {
                            self.cover_name = n;
                            self.toast("カバー画像を設定しました (曲選択に戻ると反映されます)");
                        }
                        Err(e) => self.toast(&e),
                    }
                }
            }
        }
        self.intro = damp(self.intro, 1.0, 5.0, dt);
        // 前のフレームで「保存しています」を出したので、ここで実際に保存する
        if self.saving == 2 {
            self.save(songs);
            self.saving = 0;
        }
        self.msg_t = (self.msg_t - dt).max(0.0);

        // 動画の音声のデコード待ち
        if !self.tr.ready(s) {
            draw_loading("音声を読み込んでいます", 1.0, 1.0);
            if is_key_pressed(KeyCode::Escape) {
                return Some(Go::SelectEdit(self.song));
            }
            return None;
        }

        let pos = self.tr.pos();
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let (mx, my) = crate::gfx::ui::mouse_position();
        let over_panel = self.panel_rect(w, u).contains(vec2(mx, my));
        let mut go = None;

        // ---- 曲の終わりで止める
        if self.tr.playing && pos >= self.tr.length - 0.01 {
            self.tr.pause();
            self.tr.seek(self.tr.length);
        }

        // ---- ファイル・履歴・選択・クリップボード
        let typing = self.info_open && self.field.is_some();
        if typing && !(ctrl && is_key_pressed(KeyCode::S)) {
            self.typing_input();
        } else if self.info_open && !ctrl {
            // 曲情報パネルが開いている間は、ほかのショートカットは無効 (I で閉じる)
            if is_key_pressed(KeyCode::I) {
                self.info_open = false;
            }
        } else if ctrl && is_key_pressed(KeyCode::Left) {
            self.switch_diff(self.diff.saturating_sub(1));
        } else if ctrl && is_key_pressed(KeyCode::Right) {
            self.switch_diff((self.diff + 1).min(self.diffs.len() - 1));
        } else if ctrl && is_key_pressed(KeyCode::N) {
            self.add_diff(shift);
        } else if ctrl && is_key_pressed(KeyCode::S) {
            if self.saving == 0 {
                self.saving = 1;
            }
        } else if ctrl && is_key_pressed(KeyCode::Z) && !shift {
            if let Some(prev) = self.undo.pop() {
                self.redo.push(std::mem::replace(&mut self.notes, prev));
                self.dirty = true;
                self.sel.clear();
            }
        } else if ctrl && (is_key_pressed(KeyCode::Y) || (shift && is_key_pressed(KeyCode::Z))) {
            if let Some(next) = self.redo.pop() {
                self.undo.push(std::mem::replace(&mut self.notes, next));
                self.dirty = true;
                self.sel.clear();
            }
        } else if ctrl && is_key_pressed(KeyCode::A) {
            self.sel = self.notes.iter().map(key_of).collect();
            self.toast(&format!("{} ノーツを選択", self.sel.len()));
        } else if ctrl && is_key_pressed(KeyCode::C) {
            self.copy_selected();
        } else if ctrl && is_key_pressed(KeyCode::X) {
            self.copy_selected();
            self.delete_selected();
        } else if ctrl && is_key_pressed(KeyCode::V) {
            self.paste(pos);
        } else if !ctrl {
            // ---- 再生・モード・設定
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::P) {
                self.tr.toggle();
            }
            if is_key_pressed(KeyCode::Tab) {
                self.mode3d = !self.mode3d;
            }
            if is_key_pressed(KeyCode::R) {
                self.rec = !self.rec;
                self.toast(if self.rec { "録音 ON: 再生中にキーを押した位置へノーツを置きます (長押しでロング)" } else { "録音 OFF" });
            }
            if is_key_pressed(KeyCode::C) {
                self.clicks = !self.clicks;
            }
            if is_key_pressed(KeyCode::I) {
                self.info_open = !self.info_open;
                self.field = None;
            }
            if is_key_pressed(KeyCode::F2) {
                self.set_preview(pos);
            }
            if is_key_pressed(KeyCode::F3) {
                if shift {
                    self.clear_end();
                } else {
                    self.set_end(pos);
                }
            }
            if is_key_pressed(KeyCode::M) {
                self.metro = !self.metro;
                self.toast(if self.metro { "メトロノーム ON (拍ごとにカチッ。BPM が合っているか耳で確かめられます)" } else { "メトロノーム OFF" });
            }
            for (i, k) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7, KeyCode::Key8].iter().enumerate() {
                if is_key_pressed(*k) {
                    self.div_i = i;
                }
            }
            // 再生スピード / BPM / スタート点
            if is_key_pressed(KeyCode::Minus) {
                self.set_speed_idx(-1);
            }
            if is_key_pressed(KeyCode::Equal) {
                self.set_speed_idx(1);
            }
            let bstep = if shift { 1.0 } else { 0.1 };
            if is_key_pressed(KeyCode::Comma) {
                self.set_bpm(self.bpm - bstep);
            }
            if is_key_pressed(KeyCode::Period) {
                self.set_bpm(self.bpm + bstep);
            }
            let ostep = if shift { 0.010 } else { 0.001 };
            if is_key_pressed(KeyCode::Semicolon) {
                self.set_first(self.first - ostep);
            }
            if is_key_pressed(KeyCode::Apostrophe) {
                self.set_first(self.first + ostep);
            }
            if is_key_pressed(KeyCode::T) {
                self.tap(pos);
            }
            if is_key_pressed(KeyCode::G) {
                self.set_first(pos);
                self.toast(&format!("いまの位置 ({:.0} ms) を 1 拍目にしました", self.first * 1000.0));
            }
            if is_key_pressed(KeyCode::LeftBracket) {
                self.nudge_hold(pos, -1);
            }
            if is_key_pressed(KeyCode::RightBracket) {
                self.nudge_hold(pos, 1);
            }
            if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
                if !self.sel.is_empty() {
                    self.delete_selected();
                } else {
                    self.delete_at(pos);
                }
            }
            if is_key_pressed(KeyCode::Home) {
                self.seek(0.0);
            }
            if is_key_pressed(KeyCode::End) {
                self.seek(self.tr.length);
            }

            // ---- 移動 (長押しでリピート)
            let rep = |slot: usize, key: KeyCode, dt: f32, me: &mut [f32; 4]| -> bool {
                if is_key_pressed(key) {
                    me[slot] = 0.35;
                    return true;
                }
                if is_key_down(key) {
                    me[slot] -= dt;
                    if me[slot] <= 0.0 {
                        me[slot] = 0.045;
                        return true;
                    }
                }
                false
            };
            let mut rp = self.rep;
            let cur = self.tr.pos();
            let mut np = None;
            if rep(0, KeyCode::Left, dt, &mut rp) {
                np = Some(if shift { self.beat_step(cur, -1) } else { self.step(cur, -1) });
            }
            if rep(1, KeyCode::Right, dt, &mut rp) {
                np = Some(if shift { self.beat_step(cur, 1) } else { self.step(cur, 1) });
            }
            if rep(2, KeyCode::Up, dt, &mut rp) || rep(3, KeyCode::PageUp, dt, &mut rp) {
                np = Some(self.beat_step(cur, if shift { 4 } else { 1 }));
            }
            if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::PageDown) {
                np = Some(self.beat_step(cur, if shift { -4 } else { -1 }));
            }
            self.rep = rp;
            if let Some(p) = np {
                self.seek(p);
            }
            let wheel = crate::gfx::ui::mouse_wheel().1;
            if wheel != 0.0 && !over_panel {
                if is_key_down(KeyCode::LeftControl) {
                    self.pps = (self.pps * if wheel > 0.0 { 1.15 } else { 0.87 }).clamp(80.0, 900.0);
                } else {
                    let dir = if wheel > 0.0 { 1 } else { -1 };
                    self.seek(self.step(self.tr.pos(), dir));
                }
            }

            // ---- レーンのキー
            let pos_now = self.tr.pos();
            for (l, k) in crate::settings::lane_keys().iter().enumerate() {
                self.view.set_held(l, is_key_down(*k) && l < 6);
                if is_key_pressed(*k) {
                    self.press_lane(l, pos_now);
                }
                if is_key_released(*k) {
                    self.release_lane(l, pos_now);
                }
            }
        }

        // ---- 終了 (Esc): 入力欄 → 曲情報パネル → 選択 の順に閉じてから戻る
        if is_key_pressed(KeyCode::Escape) {
            if let Some(g) = self.on_escape() {
                go = Some(g);
            }
        }

        // ---- ノーツ通過のクリック音 / メトロノーム
        let pos = self.tr.pos();
        if self.tr.playing {
            let (a, b) = (self.last_pos, pos);
            if self.clicks {
                let hits: Vec<u8> = self.notes.iter().filter(|n| n.t > a && n.t <= b).map(|n| n.lane).collect();
                for l in hits {
                    self.tr.click(CLICK_HZ[l as usize], 0.25);
                    self.view.press_flash(l as usize);
                }
            }
            if self.metro && b > a {
                let i0 = self.grid.partition_point(|g| *g <= a);
                let i1 = self.grid.partition_point(|g| *g <= b);
                for i in i0..i1 {
                    let rel = i as i32 - PRE as i32;
                    // 小節の頭は高い音、ほかの拍は低い音
                    if rel.rem_euclid(4) == 0 {
                        self.tr.click(1500.0, 0.5);
                    } else {
                        self.tr.click(1000.0, 0.35);
                    }
                }
            }
        }
        self.last_pos = pos;
        self.view.tick_visual(dt);

        // ---- 描画 (拍はグリッドから: BPM を変えるとそのとおりに動く)
        let (pulse, bidx) = self.beat_here(pos);
        let beat = if self.tr.playing { pulse } else { 0.0 };
        if self.mode3d {
            background(t, beat, hex(NPINK, 1.0));
            draw_rectangle(0.0, 0.0, w, h, hex(0x000000, 0.35));
            self.view.set_view(pos, &self.notes, if self.div() > 1 { self.div() } else { 1 });
            self.view.render_scene(s, beat, t);
        } else {
            background(t, beat, hex(NVIOLET, 1.0));
            draw_rectangle(0.0, 0.0, w, h, hex(0x000000, 0.45));
            self.draw_2d(w, h, u, pos, shift, ctrl);
        }
        // キャラクターも BPM に合わせて跳ねる (再生中)
        let (hop, sc, tilt) = crate::music::bounce(beat, bidx);
        draw_img(TEX_CHIBI, 105.0 * u, h - 165.0 * u - hop * 14.0 * u, 170.0 * u * sc, tilt * 1.4, hex(0xffffff, 0.95));
        self.draw_hud(w, h, u, pos, s);
        self.timing_panel(w, u, dt, pos);
        self.diff_bar(u, dt);
        self.info_panel(w, h, u, dt, pos);
        self.handle_scrub(w, h, u);
        toolbar(t, "譜面エディット");
        // 保存は重い (大きな動画ごと書き直す) ので、まず「保存しています」を画面に出して、次のフレームで実際に保存する
        if self.saving == 1 {
            draw_loading("保存しています", 0.9, 1.0);
            self.saving = 2;
        }
        go
    }

    // ------------------------------------------------------------ タイミングパネル
    fn panel_rect(&self, w: f32, u: f32) -> Rect {
        Rect::new(w - 318.0 * u, 156.0 * u, 304.0 * u, 360.0 * u)
    }

    /// ボタン (長押しで連続入力)。fs は文字の大きさ
    fn button(&mut self, id: u32, r: Rect, label: &str, dt: f32, u: f32, on: bool, fs: f32) -> bool {
        let (mx, my) = crate::gfx::ui::mouse_position();
        // 曲情報パネルが開いている間は、背面のボタン (id < 300) は反応しない
        let over = r.contains(vec2(mx, my)) && !(self.info_open && id < 300);
        let mut fire = false;
        if over && crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
            self.btn = Some((id, 0.4));
            fire = true;
        }
        if let Some((bid, t)) = self.btn {
            if bid == id {
                if crate::gfx::ui::is_mouse_button_down(MouseButton::Left) && over {
                    let nt = t - dt;
                    if nt <= 0.0 {
                        fire = true;
                        self.btn = Some((id, 0.07));
                    } else {
                        self.btn = Some((id, nt));
                    }
                } else {
                    self.btn = None;
                }
            }
        }
        let c = if on { hex(NPINK, 1.0) } else if over { hex(0x3a2644, 1.0) } else { hex(0x24162d, 1.0) };
        let sk = (r.h * 0.28).min(8.0 * u);
        slant(r.x, r.y, r.w, r.h, sk, c);
        slant_outline(r.x, r.y, r.w, r.h, sk, 1.0, hex(0xffffff, if over { 0.6 } else { 0.25 }));
        text_c(label, r.x + r.w * 0.5 + sk * 0.0, r.y + r.h * 0.5 + fs * 0.36, fs, if on { hex(0x2a1330, 1.0) } else { WHITE });
        fire
    }

    /// 小さなボタンを横に並べる (小数点以下の微調整用)。押されたボタンの増分を返す
    fn mini_row(&mut self, base_id: u32, x: f32, y: f32, bw: f32, items: &[(&str, f32)], dt: f32, u: f32) -> Option<f32> {
        let gap = 3.0 * u;
        let mut out = None;
        for (i, (label, delta)) in items.iter().enumerate() {
            let r = Rect::new(x + i as f32 * (bw + gap), y, bw, 24.0 * u);
            if self.button(base_id + i as u32, r, label, dt, u, false, 10.5 * u) {
                out = Some(*delta);
            }
        }
        out
    }

    /// 叩いて合わせる: 曲に合わせて拍ごとに叩くと、BPM と拍の位置 (小節の頭) が自動で決まる
    fn tap(&mut self, pos: f32) {
        let playing = self.tr.playing;
        // 再生中は曲の時刻、停止中は実時間 (この場合は BPM だけ)。音の遅れ (設定の音補正) を差し引く
        let now = if playing { pos - crate::settings::get().offset_ms as f32 / 1000.0 } else { get_time() as f32 };
        if self.tap_playing != playing || self.taps.last().map(|(t, _)| now - t > 2.5 || now < *t).unwrap_or(false) {
            self.taps.clear();
        }
        self.tap_playing = playing;
        let idx = match self.taps.len() {
            0 => 0,
            1 => 1,
            _ => {
                // 拍を 1 つ飛ばしても追従する: 推定の拍間隔で割って何拍ぶん進んだかを数える
                let iv = self.tap_fit().map(|(iv, _)| iv).unwrap_or(0.5);
                let (lt, li) = *self.taps.last().unwrap();
                li + (((now - lt) / iv).round() as i32).max(1)
            }
        };
        self.taps.push((now, idx));
        if self.taps.len() > 32 {
            self.taps.remove(0);
        }
        if self.taps.len() >= 4 {
            if let Some((iv, t0)) = self.tap_fit() {
                let bpm = 60.0 / iv;
                if (40.0..=300.0).contains(&bpm) {
                    if playing {
                        // 1 打目が小節の頭として、4 拍ぶんずつ戻して 0 秒に近い位置を 1 拍目にする
                        let bar = iv * 4.0;
                        let first = t0 - (t0 / bar).floor() * bar;
                        self.apply_timing(bpm, first);
                    } else {
                        self.apply_timing(bpm, self.first);
                    }
                }
            }
        }
    }

    /// 叩いた時刻に直線 (t = t0 + 拍番号 × 間隔) を当てはめる → (間隔, 拍番号 0 の時刻)
    fn tap_fit(&self) -> Option<(f32, f32)> {
        let n = self.taps.len() as f32;
        if self.taps.len() < 2 {
            return None;
        }
        let (mut si, mut st, mut sii, mut sit) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let base = self.taps[0].0;
        for (t, i) in &self.taps {
            let (x, y) = (*i as f32, *t - base);
            si += x;
            st += y;
            sii += x * x;
            sit += x * y;
        }
        let den = n * sii - si * si;
        if den.abs() < 1e-6 {
            return None;
        }
        let iv = (n * sit - si * st) / den;
        let t0 = (st - iv * si) / n + base;
        if iv > 0.05 {
            Some((iv, t0))
        } else {
            None
        }
    }

    /// 右のパネル: TAP / BPM / 開始点 (小数点以下まで) / 再生スピード / メトロノーム
    fn timing_panel(&mut self, w: f32, u: f32, dt: f32, pos: f32) {
        let pr = self.panel_rect(w, u);
        slant(pr.x, pr.y, pr.w, pr.h, 12.0 * u, hex(0x0a0510, 0.9));
        slant_outline(pr.x, pr.y, pr.w, pr.h, 12.0 * u, 1.0, hex(NPINK, 0.4));
        draw_rectangle(pr.x + 12.0 * u, pr.y, 90.0 * u, 3.0 * u, hex(NPINK, 1.0));
        icon_gear(pr.x + 28.0 * u, pr.y + 22.0 * u, 6.0 * u, hex(NPINK, 1.0));
        text_l("タイミング", pr.x + 42.0 * u, pr.y + 27.0 * u, 12.5 * u, hex(0xffffff, 0.9));
        if self.custom {
            text_r("編集済み", pr.x + pr.w - 22.0 * u, pr.y + 27.0 * u, 10.5 * u, hex(NYELLOW, 0.9));
        }
        let (mx, my) = crate::gfx::ui::mouse_position();
        let wheel = crate::gfx::ui::mouse_wheel().1;
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let ix = pr.x + 16.0 * u; // 内側の左端
        let iw = pr.w - 36.0 * u;

        // ---- TAP: 曲に合わせて叩く
        let ty = pr.y + 40.0 * u;
        if self.button(20, Rect::new(ix, ty, 130.0 * u, 32.0 * u), "TAP  T", dt, u, false, 14.0 * u) {
            self.tap(pos);
        }
        if self.button(21, Rect::new(ix + 136.0 * u, ty, 56.0 * u, 32.0 * u), "リセット", dt, u, false, 10.5 * u) {
            self.taps.clear();
            self.toast("タップをリセットしました");
        }
        let status = if self.taps.len() >= 4 {
            self.tap_fit().map(|(iv, _)| format!("{}回 {:.2}", self.taps.len(), 60.0 / iv)).unwrap_or_default()
        } else {
            format!("{} / 4", self.taps.len())
        };
        text_r(&status, ix + iw, ty + 21.0 * u, 11.5 * u, hex(NYELLOW, 0.95));
        text_l("再生しながら、拍ごとに叩く (最初は小節の頭)", ix + 2.0 * u, ty + 46.0 * u, 10.0 * u, hex(0xffffff, 0.4));

        // ---- BPM
        let by = pr.y + 100.0 * u;
        text_l("BPM", ix, by + 20.0 * u, 11.5 * u, hex(0xffffff, 0.6));
        text_l(&format!("{:.2}", self.bpm), ix + 70.0 * u, by + 21.0 * u, 22.0 * u, WHITE);
        let wheel_step = if shift { 0.1 } else { 0.01 };
        if wheel != 0.0 && Rect::new(ix, by, iw, 28.0 * u).contains(vec2(mx, my)) {
            self.set_bpm(self.bpm + if wheel > 0.0 { wheel_step } else { -wheel_step });
        }
        let bpm_items = [("−1", -1.0), ("−.1", -0.1), ("−.01", -0.01), ("+.01", 0.01), ("+.1", 0.1), ("+1", 1.0)];
        if let Some(d) = self.mini_row(100, ix, by + 30.0 * u, 41.0 * u, &bpm_items, dt, u) {
            self.set_bpm(self.bpm + d);
        }

        // ---- 開始点 (1 拍目の時刻)
        let sy = by + 70.0 * u;
        text_l("開始点", ix, sy + 20.0 * u, 11.5 * u, hex(0xffffff, 0.6));
        text_l(&format!("{:.0} ms", self.first * 1000.0), ix + 70.0 * u, sy + 21.0 * u, 18.0 * u, WHITE);
        if self.button(30, Rect::new(ix + iw - 44.0 * u, sy + 3.0 * u, 44.0 * u, 22.0 * u), "いま", dt, u, false, 10.5 * u) {
            self.set_first(pos);
            self.toast(&format!("いまの位置 ({:.0} ms) を 1 拍目にしました", self.first * 1000.0));
        }
        let wstep = if shift { 0.010 } else { 0.001 };
        if wheel != 0.0 && Rect::new(ix, sy, iw - 50.0 * u, 28.0 * u).contains(vec2(mx, my)) {
            self.set_first(self.first + if wheel > 0.0 { wstep } else { -wstep });
        }
        let first_items = [("−10", -0.010), ("−1", -0.001), ("+1", 0.001), ("+10", 0.010)];
        if let Some(d) = self.mini_row(120, ix, sy + 30.0 * u, 62.0 * u, &first_items, dt, u) {
            self.set_first(self.first + d);
        }

        // ---- 再生スピード
        let vy = sy + 70.0 * u;
        text_l("速度", ix, vy + 20.0 * u, 11.5 * u, hex(0xffffff, 0.6));
        text_l(&format!("x{:.2}", self.tr.speed), ix + 70.0 * u, vy + 21.0 * u, 18.0 * u, WHITE);
        if self.button(40, Rect::new(ix + iw - 56.0 * u, vy + 2.0 * u, 26.0 * u, 24.0 * u), "−", dt, u, false, 13.0 * u) {
            self.set_speed_idx(-1);
        }
        if self.button(41, Rect::new(ix + iw - 26.0 * u, vy + 2.0 * u, 26.0 * u, 24.0 * u), "+", dt, u, false, 13.0 * u) {
            self.set_speed_idx(1);
        }
        if wheel != 0.0 && Rect::new(ix, vy, iw, 28.0 * u).contains(vec2(mx, my)) {
            self.set_speed_idx(if wheel > 0.0 { 1 } else { -1 });
        }

        // ---- メトロノーム
        let my2 = vy + 38.0 * u;
        text_l("メトロノーム", ix, my2 + 20.0 * u, 11.5 * u, hex(0xffffff, 0.6));
        let on = self.metro;
        if self.button(50, Rect::new(ix + iw - 60.0 * u, my2 + 2.0 * u, 60.0 * u, 24.0 * u), if on { "ON" } else { "OFF" }, dt, u, on, 11.5 * u) {
            self.metro = !self.metro;
        }
        text_l("T TAP   , . BPM   ; ' 開始点   G 今を1拍目に", ix, pr.y + pr.h - 22.0 * u, 9.5 * u, hex(0xffffff, 0.38));
        text_l("- = 速度   M メトロノーム   ホイールでも変更", ix, pr.y + pr.h - 9.0 * u, 9.5 * u, hex(0xffffff, 0.38));
    }

    // ------------------------------------------------------------ 2D タイムライン
    fn draw_2d(&mut self, w: f32, h: f32, u: f32, pos: f32, shift: bool, ctrl: bool) {
        let lw = 64.0 * u;
        let total = lw * 7.0;
        let x0 = (w - 340.0 * u) * 0.5 - total * 0.5 + 20.0 * u;
        let y_hit = h * 0.72;
        let pps = self.pps * u;
        let top = 70.0 * u;
        let bottom = h - 122.0 * u;
        let t_top = pos + (y_hit - top) / pps;
        let t_bot = pos - (bottom - y_hit) / pps;
        let ty = |t: f32| y_hit - (t - pos) * pps;

        // レーン
        rrect(x0 - 12.0 * u, top - 10.0 * u, total + 24.0 * u, bottom - top + 20.0 * u, 18.0 * u, hex(0x0a0510, 0.88));
        for l in 0..7 {
            let c = hex(LANE_COLOR[l], 1.0);
            let x = x0 + l as f32 * lw;
            draw_rectangle(x, top, lw, bottom - top, with_a(c, if l % 2 == 0 { 0.07 } else { 0.03 }));
            draw_line(x, top, x, bottom, 1.0, hex(0xffffff, 0.12));
            text_c(LABELS[l], x + lw * 0.5, bottom + 24.0 * u, if l == 6 { 14.0 } else { 22.0 } * u, with_a(c, 0.9));
        }
        draw_line(x0 + total, top, x0 + total, bottom, 1.0, hex(0xffffff, 0.12));

        // 拍の線と分割線、小節番号
        let d = self.div();
        let i0 = self.grid.partition_point(|b| *b < t_bot).saturating_sub(1);
        let mut i = i0;
        while i + 1 < self.grid.len() && self.grid[i] <= t_top {
            let (b0, b1) = (self.grid[i], self.grid[i + 1]);
            let y = ty(b0);
            let rel = i as i32 - PRE as i32;
            let bar = rel.div_euclid(4);
            let strong = rel.rem_euclid(4) == 0;
            if y > top && y < bottom {
                draw_line(x0, y, x0 + total, y, if strong { 2.0 } else { 1.0 }, hex(0xffffff, if strong { 0.38 } else { 0.18 }));
                if strong {
                    text_r(&format!("{}", bar + 1), x0 - 20.0 * u, y + 5.0 * u, 16.0 * u, hex(0xffffff, 0.5));
                }
            }
            for k in 1..d {
                let yk = ty(b0 + (b1 - b0) * k as f32 / d as f32);
                if yk > top && yk < bottom {
                    draw_line(x0, yk, x0 + total, yk, 1.0, hex(CYAN, 0.10));
                }
            }
            i += 1;
        }

        // マーカーの線 (プレビュー / エンド)
        for (mt, label, col) in [(Some(self.meta.preview), "PREVIEW", NPINK), (self.meta.end, "END", 0xff5d73u32)] {
            if let Some(mt) = mt {
                if mt >= t_bot && mt <= t_top {
                    let y = ty(mt);
                    draw_line(x0 - 12.0 * u, y, x0 + total + 12.0 * u, y, 3.0, hex(col, 0.95));
                    text_l(label, x0 + total + 18.0 * u, y + 5.0 * u, 14.0 * u, hex(col, 1.0));
                }
            }
        }
        if let Some(e) = self.meta.end {
            // エンドより後ろは暗くする
            let y = ty(e);
            if y > top {
                draw_rectangle(x0, top, total, (y - top).min(bottom - top), hex(0x000000, 0.4));
            }
        }

        // ノーツ (選択中は白い枠で強調)
        for n in &self.notes {
            if n.t + n.dur < t_bot || n.t > t_top {
                continue;
            }
            let l = n.lane as usize;
            let c = hex(LANE_COLOR[l], 1.0);
            let x = x0 + l as f32 * lw;
            let selected = self.sel.contains(&key_of(n));
            let (yh, yt) = (ty(n.t), ty(n.t + n.dur));
            if n.dur > 0.0 {
                rrect(x + 10.0 * u, yt, lw - 20.0 * u, (yh - yt).max(4.0), 8.0 * u, with_a(c, 0.5));
                rrect_line(x + 10.0 * u, yt, lw - 20.0 * u, (yh - yt).max(4.0), 8.0 * u, 2.0, with_a(mix(c, WHITE, 0.6), 0.9));
            }
            let (nw, nh) = if l == 6 { (lw - 8.0 * u, 18.0 * u) } else { (lw - 12.0 * u, 18.0 * u) };
            if selected {
                rrect(x + (lw - nw) * 0.5 - 4.0 * u, yh - nh * 0.5 - 4.0 * u, nw + 8.0 * u, nh + 8.0 * u, 9.0 * u, hex(0xffffff, 0.35));
                if n.dur > 0.0 {
                    rrect_line(x + 8.0 * u, yt - 2.0, lw - 16.0 * u, (yh - yt).max(4.0) + 4.0, 9.0 * u, 3.0, hex(0xffffff, 0.95));
                }
            }
            rrect(x + (lw - nw) * 0.5, yh - nh * 0.5, nw, nh, 6.0 * u, mix(c, WHITE, if selected { 0.55 } else { 0.15 }));
            rrect_line(x + (lw - nw) * 0.5, yh - nh * 0.5, nw, nh, 6.0 * u, 2.0, hex(0xffffff, 0.9));
        }

        // ---- マウス
        let (mx, my) = crate::gfx::ui::mouse_position();
        let in_lanes = mx >= x0 && mx < x0 + total && my > top && my < bottom && !self.info_open;
        let lane = ((mx - x0) / lw).floor().clamp(0.0, 6.0) as u8;
        let tm = pos + (y_hit - my) / pps;
        let snapped = self.snap(tm);
        if in_lanes && self.drag.is_none() && self.rb.is_none() && !shift {
            let x = x0 + lane as f32 * lw;
            rrect(x + 6.0 * u, ty(snapped) - 9.0 * u, lw - 12.0 * u, 18.0 * u, 6.0 * u, hex(LANE_COLOR[lane as usize], 0.35));
        }
        if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) && in_lanes {
            if shift {
                // Shift+ドラッグ: 範囲選択
                self.rb = Some((mx, my));
            } else {
                self.drag = Some((lane, snapped));
                self.sel.clear();
            }
        }

        // 範囲選択の枠
        if let Some((sx, sy)) = self.rb {
            let (xa, xb) = (sx.min(mx), sx.max(mx));
            let (ya, yb) = (sy.min(my), sy.max(my));
            draw_rectangle(xa, ya, xb - xa, yb - ya, hex(CYAN, 0.16));
            draw_rectangle_lines(xa, ya, xb - xa, yb - ya, 2.0, hex(CYAN, 0.9));
            if !crate::gfx::ui::is_mouse_button_down(MouseButton::Left) {
                let moved = (xb - xa) > 5.0 || (yb - ya) > 5.0;
                if moved {
                    let l0 = ((xa - x0) / lw).floor().clamp(0.0, 6.0) as u8;
                    let l1 = ((xb - x0) / lw).floor().clamp(0.0, 6.0) as u8;
                    let (t_a, t_b) = (pos + (y_hit - yb) / pps, pos + (y_hit - ya) / pps);
                    if !ctrl {
                        self.sel.clear();
                    }
                    let picked: Vec<Key> = self.notes.iter().filter(|n| n.lane >= l0 && n.lane <= l1 && n.t + n.dur >= t_a && n.t <= t_b).map(key_of).collect();
                    for k in picked {
                        self.sel.insert(k);
                    }
                    let c = self.sel.len();
                    self.toast(&format!("{} ノーツを選択 (Del で削除 / Ctrl+C コピー)", c));
                } else {
                    // ほぼ動かさなかった = クリック: その位置のノーツの選択を切り替える
                    let step = (self.step(snapped, 1) - snapped).abs().max(0.02);
                    let hit = self.notes.iter().find(|n| n.lane == lane && tm >= n.t - step * 0.5 && tm <= n.t + n.dur + step * 0.5).map(key_of);
                    match hit {
                        Some(k) => {
                            if !self.sel.remove(&k) {
                                self.sel.insert(k);
                            }
                        }
                        None => self.sel.clear(),
                    }
                }
                self.rb = None;
            }
        }

        // 通常のクリック / ドラッグ (ロング)
        if let Some((dl, ds)) = self.drag {
            let end = self.snap(tm);
            let x = x0 + dl as f32 * lw;
            if dl != 6 && end > ds + 1e-3 {
                rrect(x + 10.0 * u, ty(end), lw - 20.0 * u, ty(ds) - ty(end), 8.0 * u, hex(LANE_COLOR[dl as usize], 0.35));
            } else {
                rrect(x + 6.0 * u, ty(ds) - 9.0 * u, lw - 12.0 * u, 18.0 * u, 6.0 * u, hex(LANE_COLOR[dl as usize], 0.45));
            }
            if !crate::gfx::ui::is_mouse_button_down(MouseButton::Left) {
                let step = self.step(ds, 1) - ds;
                if dl != 6 && end - ds > step * 0.5 {
                    self.put_hold(dl, ds, end - ds);
                } else {
                    self.toggle(dl, ds);
                    if self.clicks {
                        self.tr.click(CLICK_HZ[dl as usize], 0.3);
                    }
                }
                self.drag = None;
            }
        }
        if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Right) && in_lanes {
            // 右クリック: 選択中のノーツ上ならまとめて削除。そうでなければその位置のノーツを 1 つ消す
            let step = (self.step(snapped, 1) - snapped).abs().max(0.02);
            let idx = self.notes.iter().position(|n| n.lane == lane && tm >= n.t - step * 0.5 && tm <= n.t + n.dur + step * 0.5);
            if let Some(i) = idx {
                if self.sel.contains(&key_of(&self.notes[i])) {
                    self.delete_selected();
                } else {
                    self.push_undo();
                    self.notes.remove(i);
                }
            }
        }

        // 再生位置の線
        draw_rectangle(x0 - 12.0 * u, y_hit - 2.0, total + 24.0 * u, 4.0, hex(NPINK, 0.95));
        draw_rectangle(x0 - 12.0 * u, y_hit - 12.0 * u, total + 24.0 * u, 24.0 * u, hex(NPINK, 0.10));
    }

    // ------------------------------------------------------------ HUD
    fn draw_hud(&self, w: f32, h: f32, u: f32, pos: f32, s: &Song) {
        let _ = s;
        let d = &self.diffs[self.diff];
        // 左上: 曲・譜面 (斜めの板)
        slant_grad(-14.0 * u, 46.0 * u, 470.0 * u, 92.0 * u, 14.0 * u, hex(0x0a0510, 0.88), hex(0x1a0f24, 0.72));
        slant_outline(-14.0 * u, 46.0 * u, 470.0 * u, 92.0 * u, 14.0 * u, 1.0, hex(NPINK, 0.5));
        draw_rectangle(14.0 * u, 135.0 * u, 110.0 * u, 3.0 * u, hex(NPINK, 1.0));
        text_fit_l(&self.meta.title, 22.0 * u, 70.0 * u, 17.0 * u, 320.0 * u, WHITE);
        let (tag, tc) = if self.dirty { ("未保存", hex(NYELLOW, 1.0)) } else { ("保存済み", hex(NMINT, 1.0)) };
        draw_circle(27.0 * u, 84.0 * u, 3.0 * u, tc);
        text_l(&format!("{}   {} Lv.{}", tag, d.0, d.1), 36.0 * u, 88.0 * u, 11.0 * u, tc);
        let sel = if self.sel.is_empty() { String::new() } else { format!("   選択 {}", self.sel.len()) };
        text_l(&format!("{} ノーツ  (ロング {}){}", self.notes.len(), self.notes.iter().filter(|n| n.dur > 0.0).count(), sel), 188.0 * u, 88.0 * u, 11.0 * u, hex(0xffffff, 0.6));

        // 右上: 時刻・拍・状態
        let (i, _) = self.locate(pos);
        let rel = i as i32 - PRE as i32;
        let (bar, beat) = (rel.div_euclid(4) + 1, rel.rem_euclid(4) + 1);
        let px = w - 400.0 * u;
        slant_grad(px, 46.0 * u, 414.0 * u, 92.0 * u, 14.0 * u, hex(0x1a0f24, 0.72), hex(0x0a0510, 0.88));
        slant_outline(px, 46.0 * u, 414.0 * u, 92.0 * u, 14.0 * u, 1.0, hex(CYAN, 0.45));
        draw_rectangle(px + 270.0 * u, 135.0 * u, 110.0 * u, 3.0 * u, hex(CYAN, 1.0));
        text_l(&format!("{:02}:{:06.3}", (pos / 60.0) as u32, pos % 60.0), px + 34.0 * u, 86.0 * u, 28.0 * u, WHITE);
        text_l(&format!("小節 {}  拍 {}   1/{}   x{:.2}", bar, beat, self.div() * 4, self.tr.speed), px + 34.0 * u, 106.0 * u, 11.0 * u, hex(CYAN, 0.9));
        let (ix, iy) = (px + 40.0 * u, 123.0 * u);
        let (st, sc) = if self.tr.playing {
            if self.rec { ("録音中", hex(0xff5d73, 1.0)) } else { ("再生中", hex(0xffffff, 0.9)) }
        } else {
            ("停止", hex(0xffffff, 0.6))
        };
        if self.tr.playing && self.rec {
            draw_circle(ix, iy, 4.0 * u, sc);
        } else if self.tr.playing {
            icon_play(ix, iy, 5.0 * u, sc);
        } else {
            draw_rectangle(ix - 3.5 * u, iy - 3.5 * u, 7.0 * u, 7.0 * u, sc);
        }
        text_l(st, ix + 12.0 * u, iy + 4.0 * u, 11.0 * u, sc);
        let mode = if self.mode3d { "3D" } else { "2D" };
        let mw = 64.0 * u;
        slant(px + 330.0 * u - mw * 0.5, 112.0 * u, mw, 18.0 * u, 5.0 * u, hex(NPINK, 0.9));
        text_c(&format!("{}  Tab", mode), px + 330.0 * u, 125.0 * u, 10.0 * u, hex(0x2a1330, 1.0));

        // 下: シークバー (細く)
        let (bx, bw, by) = (30.0 * u, w - 60.0 * u, h - 30.0 * u);
        draw_rectangle(bx, by, bw, 6.0 * u, hex(0xffffff, 0.14));
        let len = self.tr.length.max(1.0);
        for n in &self.notes {
            draw_rectangle(bx + bw * n.t / len, by, 1.2, 6.0 * u, with_a(hex(LANE_COLOR[n.lane as usize], 1.0), 0.85));
        }
        let hx = bx + bw * (pos / len).clamp(0.0, 1.0);
        draw_rectangle(bx, by, (hx - bx).max(0.0), 6.0 * u, hex(NPINK, 0.35));
        draw_circle(hx, by + 3.0 * u, 6.0 * u, WHITE);
        // マーカー: プレビュー (ピンクの旗 P) とエンド (赤い旗 E。それより後ろは暗くする)
        if let Some(e) = self.meta.end {
            let ex = bx + bw * (e / len).clamp(0.0, 1.0);
            draw_rectangle(ex, by, (bx + bw - ex).max(0.0), 6.0 * u, hex(0x000000, 0.45));
            draw_rectangle(ex - 1.0, by - 8.0 * u, 2.0, 22.0 * u, hex(0xff5d73, 1.0));
            slant(ex, by - 17.0 * u, 16.0 * u, 12.0 * u, 3.0 * u, hex(0xff5d73, 1.0));
            text_c("E", ex + 8.0 * u, by - 8.0 * u, 9.0 * u, hex(0x2a1330, 1.0));
        }
        {
            let px = bx + bw * (self.meta.preview / len).clamp(0.0, 1.0);
            draw_rectangle(px - 1.0, by - 8.0 * u, 2.0, 22.0 * u, hex(NPINK, 1.0));
            slant(px, by - 17.0 * u, 16.0 * u, 12.0 * u, 3.0 * u, hex(NPINK, 1.0));
            text_c("P", px + 8.0 * u, by - 8.0 * u, 9.0 * u, hex(0x2a1330, 1.0));
        }

        // 操作ヘルプ (1 行・小さく)
        let help = if self.mode3d {
            "Enter 再生   ←→ コマ送り   S D F J K L SPACE ノーツ   R 録音   Del 削除   Ctrl+Z 取消   Ctrl+S 保存   Esc 戻る"
        } else {
            "クリック 置く/消す   ドラッグ ロング   Shift+ドラッグ 選択   Ctrl+C/X/V   Enter 再生   Ctrl+S 保存   Esc 戻る"
        };
        text_c(help, w * 0.5, h - 64.0 * u, 10.5 * u, hex(0xffffff, 0.42));

        if self.msg_t > 0.0 {
            let a = self.msg_t.min(1.0);
            let tw = text_w(&self.msg, 13.0 * u) + 50.0 * u;
            slant(w * 0.5 - tw * 0.5, 152.0 * u, tw, 32.0 * u, 8.0 * u, hex(0x1b1322, 0.96 * a));
            slant_outline(w * 0.5 - tw * 0.5, 152.0 * u, tw, 32.0 * u, 8.0 * u, 1.2, hex(NPINK, a));
            text_c(&self.msg, w * 0.5, 173.0 * u, 13.0 * u, hex(0xffffff, a));
        }
    }

    fn handle_scrub(&mut self, w: f32, h: f32, u: f32) {
        let (bx, bw, by) = (30.0 * u, w - 60.0 * u, h - 40.0 * u);
        let (mx, my) = crate::gfx::ui::mouse_position();
        if !self.info_open && crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) && my > by - 10.0 * u && my < by + 22.0 * u && mx >= bx - 10.0 && mx <= bx + bw + 10.0 {
            self.scrub = true;
        }
        if self.scrub {
            if crate::gfx::ui::is_mouse_button_down(MouseButton::Left) {
                let p = ((mx - bx) / bw).clamp(0.0, 1.0) * self.tr.length;
                self.seek(p);
            } else {
                self.scrub = false;
            }
        }
    }
}

/// 拍の時刻の一覧 (曲の前後にも延長して、どこでも編集・スナップできるようにする)
fn build_grid(s: &Song) -> Vec<f32> {
    let mut b: Vec<f32> = if s.beats.len() >= 2 {
        s.beats.clone()
    } else {
        let iv = 60.0 / s.bpm.max(1) as f32;
        (0..((s.len_s as f32 / iv) as usize + 2)).map(|k| k as f32 * iv).collect()
    };
    let (first, last) = (b[1] - b[0], b[b.len() - 1] - b[b.len() - 2]);
    let b0 = b[0];
    let bn = b[b.len() - 1];
    let mut pre: Vec<f32> = (1..=PRE).rev().map(|k| b0 - first * k as f32).collect();
    pre.append(&mut b);
    for k in 1..=PRE {
        pre.push(bn + last * k as f32);
    }
    pre
}

// ---------------------------------------------------------------- 自動テスト用 (KC_EDIT_TEST=1)
impl Editor {
    /// 編集操作が通るかを機械的に確認する: 置く → ロング → 範囲選択削除 → BPM変更 → 保存 → 読み直し → 復元
    pub fn selftest(&mut self, songs: &[Song]) -> Vec<String> {
        let mut log = Vec::new();
        // テストでユーザーの譜面を汚さないよう、ファイルをバイト単位で退避して最後に必ず戻す
        let path = songs[self.song].bundle.clone().unwrap();
        let orig = std::fs::read(&path).ok();
        let had_bak = path.with_extension("kawaiicy.bak").exists();
        let n0 = self.notes.len();
        let t = self.snap(100.0);
        self.toggle(1, t);
        log.push(format!("toggle add: {} -> {}  (expect +1)", n0, self.notes.len()));
        self.toggle(1, t);
        log.push(format!("toggle remove: -> {}  (expect {})", self.notes.len(), n0));
        self.put_hold(2, t, 1.0);
        log.push(format!("put_hold: {}", self.notes.iter().any(|n| n.lane == 2 && n.dur > 0.9)));
        // 範囲選択 → Delete → undo
        self.sel = self.notes.iter().filter(|n| n.t > 100.0 && n.t < 110.0).map(key_of).collect();
        let k = self.sel.len();
        let before = self.notes.len();
        self.delete_selected();
        log.push(format!("select+delete: selected {} , notes {} -> {}", k, before, self.notes.len()));
        if let Some(prev) = self.undo.pop() {
            self.notes = prev;
        }
        log.push(format!("undo -> {} notes (expect {})", self.notes.len(), before));
        // コピー・貼り付け
        self.sel = self.notes.iter().filter(|n| n.t > 100.0 && n.t < 106.0).map(key_of).collect();
        self.copy_selected();
        let nb = self.notes.len();
        self.paste(200.0);
        log.push(format!("copy/paste: clip {} , notes {} -> {}", self.clip.len(), nb, self.notes.len()));
        if let Some(prev) = self.undo.pop() {
            self.notes = prev;
        }
        // BPM・スタート点 → グリッド
        let (b0, f0) = (self.bpm, self.first);
        self.set_bpm(120.0);
        self.set_first(0.5);
        let s1 = self.snap(2.0);
        log.push(format!("bpm {:.2} first {:.3} -> snap(2.0) = {:.3}  (expect 2.000: 120bpm=0.5s/beat from 0.5s)", self.bpm, self.first, s1));
        // 保存 → 読み直し
        match save_chart(&songs[self.song], self.diff, &self.notes, Some((self.bpm, self.first, self.grid.iter().cloned().filter(|t| *t >= 0.0 && *t <= self.tr.length).collect()))) {
            Ok(()) => {
                let path = songs[self.song].bundle.clone().unwrap();
                match load_kawaiicy(&path) {
                    Some(s2) => log.push(format!("save+reload: bpm_exact {:.3} (set {:.3}) , offset {:.3}s (set {:.3}) , first beat {:.3}s , beats {} , notes {}", s2.bpm_exact, self.bpm, s2.offset, self.first, s2.beats.first().cloned().unwrap_or(0.0), s2.beats.len(), s2.charts[self.diff].len())),
                    None => log.push("reload FAILED".into()),
                }
                // 元に戻す (テストで譜面を汚さない): 元のタイミングで書き戻す
                self.set_bpm(b0);
                self.set_first(f0);
                let orig = songs[self.song].beats.clone();
                let _ = save_chart(&songs[self.song], self.diff, &songs[self.song].charts[self.diff], Some((songs[self.song].bpm as f32, f0, orig)));
                if let Some(s3) = load_kawaiicy(&path) {
                    log.push(format!("restored: {} notes, {} beats", s3.charts[self.diff].len(), s3.beats.len()));
                }
            }
            Err(e) => log.push(format!("save FAILED: {}", e)),
        }
        if let Some(o) = orig {
            let _ = std::fs::write(&path, o);
        }
        if !had_bak {
            let _ = std::fs::remove_file(path.with_extension("kawaiicy.bak"));
        }
        log.push("ファイルを元のバイト列に戻しました".to_string());
        log
    }
}

// ---------------------------------------------------------------- TAP の自動テスト (KC_TAP_TEST=1)
impl Editor {
    /// 人が叩いたような少しずれたタップ列を流して、BPM と拍の位置が合うか確かめる
    pub fn tap_selftest(&mut self) -> Vec<String> {
        let mut log = Vec::new();
        // 真の BPM 128.4・1 打目 3.250 s (小節の頭) を ±12ms のばらつきで叩く。途中で 1 拍飛ばす
        let (true_bpm, t0) = (128.4f32, 3.250f32);
        let iv = 60.0 / true_bpm;
        self.tr.pos0_for_test(true);
        let mut rng = 12345u32;
        let mut jitter = || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (((rng >> 8) as f32 / 8388608.0) - 1.0) * 0.012
        };
        for (n, k) in (0..16).enumerate() {
            if k == 7 {
                continue; // 1 拍叩き忘れ
            }
            let t = t0 + k as f32 * iv + jitter();
            self.tr.set_pos_for_test(t);
            self.tap(t);
            if n == 3 || n == 8 || n == 14 {
                log.push(format!("after {:>2} taps: bpm {:.3}  first {:.4}s", self.taps.len(), self.bpm, self.first));
            }
        }
        // 1 打目が小節の頭 → 4 拍ごとに戻した 1 拍目は、(t0 を 4 拍ぶんの長さで割った余り)
        let bar = iv * 4.0;
        let expect_first = t0 - (t0 / bar).floor() * bar;
        log.push(format!("expected: bpm {:.3}  first {:.4}s   -> bpm error {:+.3}  first error {:+.1} ms", true_bpm, expect_first, self.bpm - true_bpm, (self.first - expect_first) * 1000.0));
        log
    }
}

// ---------------------------------------------------------------- 難易度の切り替え・追加
const DIFF_ORDER: [&str; 4] = ["EASY", "NORMAL", "HYPER", "EXTRA"];

fn default_level(name: &str) -> u8 {
    match name {
        "EASY" => 3,
        "NORMAL" => 6,
        "HYPER" => 10,
        _ => 13,
    }
}

impl Editor {
    /// 編集する難易度を切り替える (編集中の内容は保持される。保存は Ctrl+S でまとめて)
    fn switch_diff(&mut self, i: usize) {
        if i == self.diff || i >= self.diffs.len() {
            return;
        }
        self.charts[self.diff] = std::mem::take(&mut self.notes);
        self.diff = i;
        self.notes = std::mem::take(&mut self.charts[i]);
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        let name = self.diffs[i].0.clone();
        self.toast(&format!("{} を編集します", name));
    }

    /// 難易度を追加する (EASY → NORMAL → HYPER → EXTRA のうち、まだないものを順番どおりの位置へ)。copy なら今の譜面を元にする
    fn add_diff(&mut self, copy: bool) {
        let Some(&name) = DIFF_ORDER.iter().find(|n| !self.diffs.iter().any(|d| d.0 == **n)) else {
            self.toast("難易度は 4 つまでです");
            return;
        };
        let rank = |n: &str| DIFF_ORDER.iter().position(|x| *x == n).unwrap_or(9);
        let at = self.diffs.iter().filter(|d| rank(&d.0) < rank(name)).count();
        self.charts[self.diff] = std::mem::take(&mut self.notes);
        let base = if copy { self.charts[self.diff].clone() } else { Vec::new() };
        self.diffs.insert(at, (name.to_string(), default_level(name)));
        self.charts.insert(at, base);
        self.diff = at;
        self.notes = std::mem::take(&mut self.charts[at]);
        self.undo.clear();
        self.redo.clear();
        self.sel.clear();
        self.dirty = true;
        self.toast(&format!("{} を追加しました{}", name, if copy { " (今の譜面をコピー)" } else { " (空の譜面)" }));
    }

    fn set_level(&mut self, delta: i32) {
        self.edits += 1;
        let l = (self.diffs[self.diff].1 as i32 + delta).clamp(1, 20) as u8;
        if l != self.diffs[self.diff].1 {
            self.diffs[self.diff].1 = l;
            self.dirty = true;
        }
    }

    /// 左上パネルの難易度チップ・レベル・曲情報ボタン
    fn diff_bar(&mut self, u: f32, dt: f32) {
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let y = 106.0 * u;
        let n = self.diffs.len();
        let mut x = 22.0 * u;
        for i in 0..n {
            let name = self.diffs[i].0.clone();
            if self.button(200 + i as u32, Rect::new(x, y, 62.0 * u, 22.0 * u), &name, dt, u, i == self.diff, 10.5 * u) {
                self.switch_diff(i);
            }
            x += 66.0 * u;
        }
        if n < DIFF_ORDER.len() && self.button(210, Rect::new(x, y, 26.0 * u, 22.0 * u), "＋", dt, u, false, 12.0 * u) {
            self.add_diff(shift);
        }
        if self.button(211, Rect::new(350.0 * u, y, 86.0 * u, 22.0 * u), "曲情報  I", dt, u, self.info_open, 10.5 * u) {
            self.info_open = !self.info_open;
            self.field = None;
        }
        // レベル
        text_l("Lv", 352.0 * u, 86.0 * u, 11.0 * u, hex(0xffffff, 0.55));
        if self.button(220, Rect::new(372.0 * u, 74.0 * u, 22.0 * u, 18.0 * u), "−", dt, u, false, 11.0 * u) {
            self.set_level(-1);
        }
        if self.button(221, Rect::new(398.0 * u, 74.0 * u, 22.0 * u, 18.0 * u), "+", dt, u, false, 11.0 * u) {
            self.set_level(1);
        }
    }
}

// ---------------------------------------------------------------- 難易度・新曲の自動テスト (KC_DIFF_TEST=1)
impl Editor {
    /// 難易度を追加して保存 → 読み直し。ファイルは最後にバイト単位で元へ戻す
    pub fn diff_selftest(&mut self, songs: &[Song]) -> Vec<String> {
        let mut log = Vec::new();
        let path = songs[self.song].bundle.clone().unwrap();
        let orig = std::fs::read(&path).ok();
        let had_bak = path.with_extension("kawaiicy.bak").exists();
        log.push(format!("before: diffs {:?}", self.diffs.iter().map(|d| format!("{} Lv{}", d.0, d.1)).collect::<Vec<_>>()));
        let n0 = self.notes.len();
        self.add_diff(true); // 今の譜面をコピー
        log.push(format!("add(copy): diffs {:?} , current #{} has {} notes (copied from {})", self.diffs.iter().map(|d| d.0.clone()).collect::<Vec<_>>(), self.diff, self.notes.len(), n0));
        self.add_diff(false);
        self.set_level(2);
        let names: Vec<String> = self.diffs.iter().map(|d| format!("{} Lv{}", d.0, d.1)).collect();
        log.push(format!("add(empty)+level: {:?} , current #{} has {} notes", names, self.diff, self.notes.len()));
        self.toggle(2, 5.0);
        self.switch_diff(0);
        log.push(format!("switch -> #{} {} ({} notes); other chart kept: {}", self.diff, self.diffs[0].0, self.notes.len(), self.charts.iter().map(|c| c.len().to_string()).collect::<Vec<_>>().join("/")));
        let mut all = self.charts.clone();
        all[self.diff] = self.notes.clone();
        match save_all(&songs[self.song], &self.diffs, &all, None, None) {
            Ok(()) => match load_kawaiicy(&path) {
                Some(s2) => log.push(format!(
                    "save+reload: diffs {:?} , notes {:?} , audio {} cover {} beats {}",
                    s2.diffs.iter().map(|d| format!("{} Lv{}", d.name, d.level)).collect::<Vec<_>>(),
                    s2.charts.iter().map(|c| c.len()).collect::<Vec<_>>(),
                    s2.audio.is_some() || s2.audio_entry.is_some(),
                    s2.cover.is_some(),
                    s2.beats.len()
                )),
                None => log.push("reload FAILED".into()),
            },
            Err(e) => log.push(format!("save FAILED: {}", e)),
        }
        if let Some(o) = orig {
            let _ = std::fs::write(&path, o);
        }
        if !had_bak {
            let _ = std::fs::remove_file(path.with_extension("kawaiicy.bak"));
        }
        log.push("ファイルを元のバイト列に戻しました".to_string());
        log
    }
}

/// 新曲作成のテスト: 元の mp3 から一時フォルダに .kawaiicy を作り、読み直す
pub fn newsong_selftest(media: &str) -> Vec<String> {
    let mut log = Vec::new();
    let tmp = std::env::temp_dir().join("kc_newsong_test");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).ok();
    // SAFETY: 単独実行のテスト。環境変数は他スレッドで読まれない
    unsafe { std::env::set_var("KC_SCORE_DIR", &tmp) };
    match crate::newsong::create(std::path::Path::new(media)) {
        Ok(p) => {
            log.push(format!("created: {}", p.strip_prefix(&tmp).unwrap_or(&p).display()));
            match load_kawaiicy(&p) {
                Some(s) => log.push(format!(
                    "loaded: title '{}' artist '{}' len {}s bpm {} diffs {:?} notes {:?} beats {} audio {} cover {}",
                    s.title,
                    s.artist,
                    s.len_s,
                    s.bpm_exact,
                    s.diffs.iter().map(|d| d.name).collect::<Vec<_>>(),
                    s.charts.iter().map(|c| c.len()).collect::<Vec<_>>(),
                    s.beats.len(),
                    s.audio.is_some() || s.audio_entry.is_some(),
                    s.cover.is_some()
                )),
                None => log.push("load FAILED".into()),
            }
            // 同名をもう一度作ると _2 になる
            if let Ok(p2) = crate::newsong::create(std::path::Path::new(media)) {
                log.push(format!("second create: {}", p2.strip_prefix(&tmp).unwrap_or(&p2).display()));
            }
        }
        Err(e) => log.push(format!("create FAILED: {}", e)),
    }
    let _ = std::fs::remove_dir_all(&tmp);
    log
}

// ---------------------------------------------------------------- 曲情報・マーカー
fn fmt_time(t: f32) -> String {
    format!("{:02}:{:06.3}", (t / 60.0) as u32, t % 60.0)
}

impl Editor {
    fn mark_edit(&mut self) {
        self.edits += 1;
        self.dirty = true;
    }

    /// プレビューマーカー: 曲選択・ホームで流す開始位置
    fn set_preview(&mut self, pos: f32) {
        self.meta.preview = (pos * 1000.0).round() / 1000.0;
        self.mark_edit();
        self.toast(&format!("プレビュー位置を {} にしました (曲選択・ホームで、ここから流れます)", fmt_time(self.meta.preview)));
    }

    /// エンドマーカー: 曲の余韻が長すぎるとき、ここで曲を終える
    fn set_end(&mut self, pos: f32) {
        self.meta.end = Some((pos * 1000.0).round() / 1000.0);
        self.mark_edit();
        self.toast(&format!("エンドマーカーを {} にしました (プレイ・BGM はここで終わります)", fmt_time(pos)));
    }

    fn clear_end(&mut self) {
        if self.meta.end.take().is_some() {
            self.mark_edit();
            self.toast("エンドマーカーを外しました");
        }
    }

    fn field_mut(&mut self, i: usize) -> &mut String {
        match i {
            0 => &mut self.meta.title,
            1 => &mut self.meta.artist,
            _ => &mut self.meta.charter,
        }
    }

    /// 入力欄に文字を打つ。日本語は IME で確定した文字が入る。Ctrl+V で貼り付け、Backspace で削除、Enter / Tab で次の欄
    fn typing_input(&mut self) {
        let Some(fi) = self.field else { return };
        ime_at(screen_width() * 0.5, screen_height() * 0.4 + fi as f32 * 40.0);
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let mut changed = false;
        while let Some(c) = get_char_pressed() {
            if !c.is_control() && !ctrl {
                self.field_mut(fi).push(c);
                changed = true;
            }
        }
        if ctrl && is_key_pressed(KeyCode::V) {
            if let Some(s) = macroquad::miniquad::window::clipboard_get() {
                let s: String = s.chars().filter(|c| !c.is_control()).collect();
                self.field_mut(fi).push_str(&s);
                changed = true;
            }
        }
        // Backspace: 押しっぱなしで連続削除
        if is_key_pressed(KeyCode::Backspace) {
            self.bs_t = 0.4;
            changed |= self.field_mut(fi).pop().is_some();
        } else if is_key_down(KeyCode::Backspace) {
            self.bs_t -= get_frame_time();
            if self.bs_t <= 0.0 {
                self.bs_t = 0.04;
                changed |= self.field_mut(fi).pop().is_some();
            }
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Tab) {
            self.field = if fi >= 2 { None } else { Some(fi + 1) };
        }
        if changed {
            self.mark_edit();
        }
    }

    /// 曲情報パネル: 曲名・アーティスト・譜面作者の入力と、プレビュー/エンドマーカーの設定
    fn info_panel(&mut self, w: f32, h: f32, u: f32, dt: f32, pos: f32) {
        if !self.info_open {
            return;
        }
        let (pw, ph) = (600.0 * u, 392.0 * u);
        let (px, py) = ((w - pw) * 0.5, (h - ph) * 0.5 - 20.0 * u);
        draw_rectangle(0.0, 0.0, w, h, hex(0x05030a, 0.6));
        slant(px, py, pw, ph, 14.0 * u, hex(0x120a1c, 0.98));
        slant_outline(px, py, pw, ph, 14.0 * u, 1.2, hex(NPINK, 0.7));
        draw_rectangle(px + 14.0 * u, py, 120.0 * u, 3.0 * u, hex(NPINK, 1.0));
        icon_list(px + 38.0 * u, py + 32.0 * u, 7.0 * u, hex(NPINK, 1.0));
        text_l("曲情報", px + 54.0 * u, py + 37.0 * u, 17.0 * u, WHITE);
        text_r("クリックで入力   Enter 次へ   Esc 閉じる", px + pw - 34.0 * u, py + 36.0 * u, 11.0 * u, hex(0xffffff, 0.45));

        let (mx, my) = crate::gfx::ui::mouse_position();
        let labels = ["曲名", "アーティスト", "譜面作者"];
        for i in 0..3 {
            let y = py + 58.0 * u + i as f32 * 48.0 * u;
            text_l(labels[i], px + 34.0 * u, y + 22.0 * u, 12.0 * u, hex(0xffffff, 0.65));
            let r = Rect::new(px + 150.0 * u, y, pw - 190.0 * u, 34.0 * u);
            let focus = self.field == Some(i);
            if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
                if r.contains(vec2(mx, my)) {
                    self.field = Some(i);
                } else if focus {
                    self.field = None;
                }
            }
            draw_rectangle(r.x, r.y, r.w, r.h, if focus { hex(0x2a1a38, 1.0) } else { hex(0x0c0812, 0.9) });
            if focus {
                draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, hex(NPINK, 0.95));
            } else {
                draw_rectangle(r.x, r.y + r.h - 1.0, r.w, 1.0, hex(0xffffff, 0.2));
            }
            let text = match i {
                0 => self.meta.title.clone(),
                1 => self.meta.artist.clone(),
                _ => self.meta.charter.clone(),
            };
            // 入力中は末尾 (打っている所) が見えるように、はみ出す分は左を省略する
            let maxw = r.w - 24.0 * u;
            let shown = if focus { fit_tail(&text, 15.0 * u, maxw) } else { fit_text(&text, 15.0 * u, maxw) };
            text_l(&shown, r.x + 12.0 * u, r.y + 23.0 * u, 15.0 * u, WHITE);
            if focus && (get_time() * 2.0) as i64 % 2 == 0 {
                draw_rectangle(r.x + 14.0 * u + text_w(&shown, 15.0 * u), r.y + 7.0 * u, 1.6, 20.0 * u, hex(NPINK, 1.0));
            }
        }

        // マーカー
        let my0 = py + 58.0 * u + 3.0 * 48.0 * u + 10.0 * u;
        draw_rectangle(px + 34.0 * u, my0 - 6.0 * u, pw - 68.0 * u, 1.0, hex(0xffffff, 0.12));
        draw_rectangle(px + 34.0 * u, my0 + 8.0 * u, 3.0 * u, 18.0 * u, hex(NPINK, 1.0));
        text_l("プレビュー", px + 44.0 * u, my0 + 22.0 * u, 12.0 * u, hex(0xffffff, 0.8));
        text_l(&fmt_time(self.meta.preview), px + 150.0 * u, my0 + 23.0 * u, 17.0 * u, WHITE);
        if self.button(300, Rect::new(px + 290.0 * u, my0 + 4.0 * u, 140.0 * u, 26.0 * u), "いまの位置  F2", dt, u, false, 11.0 * u) {
            self.set_preview(pos);
        }
        if self.button(301, Rect::new(px + 436.0 * u, my0 + 4.0 * u, 70.0 * u, 26.0 * u), "移動", dt, u, false, 11.0 * u) {
            self.seek(self.meta.preview);
        }
        let ey = my0 + 42.0 * u;
        draw_rectangle(px + 34.0 * u, ey + 8.0 * u, 3.0 * u, 18.0 * u, hex(NYELLOW, 1.0));
        text_l("エンド", px + 44.0 * u, ey + 22.0 * u, 12.0 * u, hex(0xffffff, 0.8));
        match self.meta.end {
            Some(e) => text_l(&fmt_time(e), px + 150.0 * u, ey + 23.0 * u, 17.0 * u, WHITE),
            None => text_l("なし (曲の最後まで)", px + 150.0 * u, ey + 22.0 * u, 12.0 * u, hex(0xffffff, 0.5)),
        }
        if self.button(302, Rect::new(px + 290.0 * u, ey + 4.0 * u, 140.0 * u, 26.0 * u), "いまの位置  F3", dt, u, false, 11.0 * u) {
            self.set_end(pos);
        }
        if self.button(303, Rect::new(px + 436.0 * u, ey + 4.0 * u, 70.0 * u, 26.0 * u), "外す", dt, u, false, 11.0 * u) {
            self.clear_end();
        }
        if self.button(304, Rect::new(px + 512.0 * u, ey + 4.0 * u, 54.0 * u, 26.0 * u), "移動", dt, u, false, 11.0 * u) {
            if let Some(e) = self.meta.end {
                self.seek(e);
            }
        }
        // カバー画像
        let cy = ey + 40.0 * u;
        draw_rectangle(px + 34.0 * u, cy + 8.0 * u, 3.0 * u, 18.0 * u, hex(CYAN, 1.0));
        text_l("カバー画像", px + 44.0 * u, cy + 22.0 * u, 12.0 * u, hex(0xffffff, 0.8));
        let cn = if self.cover_name.is_empty() { "背景・ジャケットに使う画像 (短辺 300px 以上)".to_string() } else { format!("設定しました: {}", self.cover_name) };
        text_l(&cn, px + 150.0 * u, cy + 22.0 * u, 11.0 * u, hex(0xffffff, if self.cover_name.is_empty() { 0.5 } else { 0.9 }));
        if self.button(305, Rect::new(px + pw - 34.0 * u - 130.0 * u, cy + 4.0 * u, 130.0 * u, 26.0 * u), "画像を選ぶ", dt, u, false, 11.0 * u) {
            self.cover_req = true;
        }
        text_l("エンドマーカー: 曲の余韻が長いときに付けます。プレイと BGM はここで終わります。", px + 34.0 * u, ey + 96.0 * u, 10.5 * u, hex(0xffffff, 0.4));
        text_l("曲名などは Ctrl+S で保存したときに .kawaiicy へ記録されます。", px + 34.0 * u, ey + 112.0 * u, 10.5 * u, hex(0xffffff, 0.4));
    }
}

impl Editor {
    /// Esc の動き。未保存の編集があるときは「もう一度 Esc」で戻る。確認を出したあとさらに編集したら、また確認を出し直す
    fn on_escape(&mut self) -> Option<Go> {
        if self.field.is_some() {
            self.field = None;
        } else if self.info_open {
            self.info_open = false;
        } else if !self.sel.is_empty() {
            self.sel.clear();
        } else if self.dirty && self.confirm_at != Some(self.edits) {
            self.confirm_at = Some(self.edits);
            self.toast("未保存の変更があります。Ctrl+S で保存 / もう一度 Esc で破棄して戻る");
        } else {
            return Some(if self.saved_any { Go::ReloadEdit(self.song) } else { Go::SelectEdit(self.song) });
        }
        None
    }

    /// 自動テスト (KC_META_TEST=1): Esc の確認の出し直し / 曲情報・マーカーの保存と読み直し
    pub fn meta_selftest(&mut self, songs: &[Song]) -> Vec<String> {
        let mut log = Vec::new();
        // Esc: 編集なし → すぐ戻る
        log.push(format!("Esc (no edits) -> {}", if self.on_escape().is_some() { "exit" } else { "prompt" }));
        // 編集 → Esc → 確認 / もう一度 Esc → 戻る
        self.toggle(1, 3.0);
        let a = self.on_escape().is_some();
        let b = self.on_escape().is_some();
        log.push(format!("edit, Esc -> {} , Esc again -> {}   (expect prompt, exit)", if a { "exit" } else { "prompt" }, if b { "exit" } else { "prompt" }));
        // 確認のあとにさらに編集 → Esc → また確認 → もう一度 Esc → 戻る
        self.toggle(2, 4.0);
        let c = self.on_escape().is_some();
        let d = self.on_escape().is_some();
        log.push(format!("edit again, Esc -> {} , Esc again -> {}   (expect prompt, exit)", if c { "exit" } else { "prompt" }, if d { "exit" } else { "prompt" }));
        // 曲情報パネルが開いている間は、Esc でまずパネルを閉じる
        self.info_open = true;
        self.field = Some(0);
        let e1 = self.on_escape().is_some();
        let e2 = (self.field.is_none(), self.info_open);
        let e3 = self.on_escape().is_some();
        log.push(format!("Esc in field -> exit {} (field closed {} , panel open {}) ; Esc -> exit {} (panel open {})", e1, e2.0, e2.1, e3, self.info_open));

        // 曲情報・マーカーの保存と読み直し (ファイルは最後に元へ戻す)
        let path = songs[self.song].bundle.clone().unwrap();
        let orig = std::fs::read(&path).ok();
        let had_bak = path.with_extension("kawaiicy.bak").exists();
        self.meta = Meta { title: "とても長いタイトルのテスト曲 〜 The Quick Brown Fox Jumps Over The Lazy Dog 〜".into(), artist: "テスト Artist".into(), charter: "mashi".into(), preview: 42.5, end: Some(150.25) };
        let mut all = self.charts.clone();
        all[self.diff] = self.notes.clone();
        match save_all(&songs[self.song], &self.diffs, &all, None, Some(&self.meta)) {
            Ok(()) => match load_kawaiicy(&path) {
                Some(s2) => log.push(format!(
                    "save+reload: title '{}' / artist '{}' / charter '{}' / preview {:.3}s / end {:?} / audio {} cover {} beats {}",
                    s2.title,
                    s2.artist,
                    s2.charter,
                    s2.preview,
                    s2.end,
                    s2.audio.is_some() || s2.audio_entry.is_some(),
                    s2.cover.is_some(),
                    s2.beats.len()
                )),
                None => log.push("reload FAILED".into()),
            },
            Err(e) => log.push(format!("save FAILED: {}", e)),
        }
        if std::env::var("KC_DUMP_HEADER").is_ok() {
            use std::io::Read;
            let mut z = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
            let mut t = String::new();
            z.by_name("chart.txt").unwrap().read_to_string(&mut t).unwrap();
            for l in t.lines().take(22) {
                log.push(format!("  | {}", l.chars().take(70).collect::<String>()));
            }
        }
        if let Some(o) = orig {
            let _ = std::fs::write(&path, o);
        }
        if !had_bak {
            let _ = std::fs::remove_file(path.with_extension("kawaiicy.bak"));
        }
        log.push("ファイルを元のバイト列に戻しました".to_string());
        log
    }
}
