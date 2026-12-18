use crate::data::*;
use crate::gfx::*;
use crate::Go;
use macroquad::prelude::*;

pub struct Select {
    sel: usize,
    diff: usize,
    /// ビジュアライザーの各バーの高さ (本物のスペクトラム 0..1)
    spec: [f32; 44],
    scroll: f32,
    change: f32, // 選曲変更時に 1→0 (パネルのスライドイン)
    diff_x: f32,
    /// 選んでいる曲の難易度の数 (なめらかに変わる)。難易度リストの高さに使う
    rows_f: f32,
    gauges: [f32; 4],
    intro: f32,
    tab: usize, // 0=Details 1=Ranking
    tab_x: f32,
    n: usize,
    since: f32,
    note: (String, f32),
    /// 新曲の作成待ち: (元ファイル, 段階)。1 = 「作っています」を画面に出す / 2 = 実際に作る
    creating: Option<(std::path::PathBuf, u8)>,
    /// 譜面作成の曲選択か (true なら決定でエディタを開く)
    edit: bool,
    last_sel: usize,
    last_diff: usize,
    /// 削除の確認を出している曲
    confirm: Option<usize>,
    cover_cur: usize,
    cover_prev: Option<usize>,
    cfade: f32,
    /// 検索: 入力中の文字・入力欄にフォーカスがあるか・絞り込まれた曲 (songs の index)・BS 連打の待ち
    query: String,
    focus: bool,
    vis: Vec<usize>,
    bs_t: f32,
    /// 並び替え・グループの選び方 (SORTS / GROUPS の番号)
    sort: usize,
    group: usize,
}

impl Select {
    /// Discord のアクティビティ用: (編集モードか)
    pub fn is_edit(&self) -> bool {
        self.edit
    }

    /// 開発用: KC_CONFIRM=1 で削除の確認ダイアログを最初から出す
    pub fn dev_confirm(&mut self) {
        if std::env::var("KC_CONFIRM").is_ok() && self.confirm.is_none() {
            self.confirm = Some(self.sel);
        }
    }
}

impl Select {
    pub fn new(sel: usize, n: usize) -> Self {
        Select { sel, spec: [0.0; 44], diff: 2, scroll: sel as f32 - 3.0, change: 1.0, diff_x: 2.0, rows_f: 3.0, gauges: [0.0; 4], intro: 0.0, tab: 1, tab_x: 1.0, n, since: 0.0, note: match crate::library::take_message() { Some(m) => (m, 4.0), None => (String::new(), 0.0) }, creating: None, edit: false, last_sel: sel, last_diff: 2, confirm: None, cover_cur: sel, cover_prev: None, cfade: 1.0, query: std::env::var("KC_QUERY").unwrap_or_default(), focus: std::env::var("KC_QUERY").is_ok(), vis: (0..n).collect(), bs_t: 0.0, sort: std::env::var("KC_SORT").ok().and_then(|s| s.parse().ok()).unwrap_or(0), group: std::env::var("KC_GROUP").ok().and_then(|s| s.parse().ok()).unwrap_or(0) }
    }

    fn card_geom(&self, i: usize, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let u = h / 720.0;
        let n = self.n as f32;
        let off = (i as f32 - self.scroll + n * 0.5).rem_euclid(n) - n * 0.5;
        let near = (1.0 - off.abs()).max(0.0);
        let cw = 840.0 * u;
        let ch = 64.0 * u;
        let pitch = 74.0 * u;
        let exp = self.rows_f * 34.0 * u + 12.0 * u;
        let x = w - 680.0 * u + off.abs().powf(1.3) * 28.0 * u - near * 64.0 * u + (1.0 - self.intro) * 600.0 * u;
        let cy = (170.0 * u + h - 70.0 * u) * 0.5 - exp * 0.45;
        let y = cy - ch * 0.5 + off * pitch + exp * smooth(off.clamp(0.0, 1.0));
        let _ = cw;
        (x, y, off, near)
    }

    /// 譜面が 1 つもないとき: 案内の文字だけ出す (下の「取り込み」などは使える)
    fn frame_empty(&mut self, dt: f32, t: f64, w: f32, h: f32, u: f32) -> Option<Go> {
        self.intro = damp(self.intro, 1.0, 5.0, dt);
        let beat = pulse(t, 120.0);
        background(t, beat, hex(NPINK, 1.0));
        let a = self.intro.min(1.0);
        text_c("新しい曲を入れましょう", w * 0.5, h * 0.46, 30.0 * u, hex(0xffffff, a));
        text_c("下の「取り込み」か、.kawaiicy をドラッグ&ドロップ", w * 0.5, h * 0.46 + 34.0 * u, 13.0 * u, hex(0xffffff, 0.6 * a));
        self.draw_bottom(w, h, t, beat);
        toolbar(t, if self.edit { "譜面作成 - 編集する曲を選んでください" } else { "曲選択" });
        let mut go = None;
        if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
            let (mx, my) = crate::gfx::ui::mouse_position();
            let m = vec2(mx, my);
            if Rect::new(14.0 * u, h - 50.0 * u, 164.0 * u, 42.0 * u).contains(m) {
                go = Some(Go::Title);
            }
            for (lab, _, r) in self.bottom_tabs(w, h) {
                if r.contains(m) {
                    match lab {
                        "新曲" => go = self.add_song(),
                        "取り込み" => go = self.import_files(),
                        "オプション" => go = Some(Go::Settings(None)),
                        _ => {}
                    }
                }
            }
        }
        if crate::gfx::keys::is_key_pressed(KeyCode::Escape) {
            go = Some(Go::Title);
        }
        go
    }

    pub fn frame(&mut self, dt: f32, t: f64, songs: &[Song], music: &mut crate::music::Music) -> Option<Go> {
        let (w, h) = (screen_width(), screen_height());
        if songs.is_empty() {
            return self.frame_empty(dt, t, w, h, h / 720.0);
        }
        if self.confirm.is_some() {
            crate::gfx::set_key_block(true);
            crate::gfx::set_mouse_block(true);
        }
        let u = h / 720.0;
        let n = songs.len();
        // 新曲の作成 (前のフレームで「作っています」を出したので、ここで実際に作る)
        if let Some((m, 2)) = self.creating.clone() {
            self.creating = None;
            match crate::newsong::create(&m) {
                Ok(p) => return Some(Go::EditNew(p)),
                Err(e) => self.note = (format!("新曲を作れませんでした: {}", e), 4.0),
            }
        }
        let mut go = None;

        self.intro = damp(self.intro, 1.0, 5.0, dt);
        // ---- 検索の絞り込み (曲名・アーティスト。空白で区切った語がすべて含まれる曲だけ)
        let terms: Vec<String> = self.query.to_lowercase().split_whitespace().map(|s| s.to_string()).collect();
        self.vis = (0..n)
            .filter(|i| {
                let hay = format!("{} {}", songs[*i].title, songs[*i].artist).to_lowercase();
                terms.iter().all(|t| hay.contains(t.as_str()))
            })
            .collect();
        // 並び替え (グループがあれば、グループ → 並び替えの順)
        let (sort, group) = (self.sort, self.group);
        self.vis.sort_by(|a, b| group_key(&songs[*a], group).cmp(&group_key(&songs[*b], group)).then_with(|| sort_cmp(&songs[*a], &songs[*b], sort)));
        self.n = self.vis.len();
        let vn = self.vis.len();
        // いまの曲が絞り込みから外れたら、先頭の曲へ
        if vn > 0 && !self.vis.contains(&self.sel) {
            self.sel = self.vis[0];
            self.change = 1.0;
        }
        let nf = vn.max(1) as f32;
        let spos = self.vis.iter().position(|i| *i == self.sel).unwrap_or(0) as f32;
        let dd = (spos - self.scroll + nf * 0.5).rem_euclid(nf) - nf * 0.5;
        self.scroll = (self.scroll + dd * (1.0 - (-11.0 * dt).exp())).rem_euclid(nf);
        self.change = damp(self.change, 0.0, 9.0, dt);
        // 曲が自動で (または次へ/前へで) 切り替わったら、カーソルも追従する (osu! と同じ)
        if let Some(i) = music.take_auto() {
            if i != self.sel {
                self.sel = i;
                self.change = 1.0;
            }
            self.last_sel = self.sel;
            self.since = 1.0;
        }
        self.diff_x = damp(self.diff_x, self.diff as f32, 16.0, dt);
        let want_rows = songs.get(self.sel).map(|s| s.diffs.len()).unwrap_or(3).max(1) as f32;
        self.rows_f = damp(self.rows_f, want_rows, 16.0, dt);
        self.tab_x = damp(self.tab_x, self.tab as f32, 14.0, dt);

        // ---- input
        let prev = (self.sel, self.diff);
        let (mx, my) = crate::gfx::ui::mouse_position();
        let m = vec2(mx, my);
        let sbar = Rect::new(w * 0.5, 44.0 * u, w - w * 0.5 - 16.0 * u, 36.0 * u);
        // このフレームの最初に、検索欄へ入力中だったか。Enter で入力を終えたフレームに、曲が始まってしまわないように使う
        let typing_at_start = self.focus;
        // 検索欄: クリックか "/" でフォーカス (入力中は、文字キーが曲の操作にならない)
        if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
            self.focus = sbar.contains(m);
        }
        if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::Slash) {
            self.focus = true;
            while crate::gfx::keys::get_char_pressed().is_some() {} // "/" 自体は入力しない
        }
        if self.focus {
            let ctrl = crate::gfx::keys::is_key_down(KeyCode::LeftControl) || crate::gfx::keys::is_key_down(KeyCode::RightControl);
            while let Some(c) = crate::gfx::keys::get_char_pressed() {
                if !c.is_control() && !ctrl && self.query.chars().count() < 60 {
                    self.query.push(c);
                }
            }
            if ctrl && crate::gfx::keys::is_key_pressed(KeyCode::V) {
                if let Some(s) = macroquad::miniquad::window::clipboard_get() {
                    self.query.extend(s.chars().filter(|c| !c.is_control()).take(60));
                }
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Backspace) {
                self.bs_t = 0.4;
                self.query.pop();
            } else if crate::gfx::keys::is_key_down(KeyCode::Backspace) {
                self.bs_t -= dt;
                if self.bs_t <= 0.0 {
                    self.bs_t = 0.04;
                    self.query.pop();
                }
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Enter) {
                self.focus = false;
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Escape) {
                if self.query.is_empty() {
                    self.focus = false;
                } else {
                    self.query.clear();
                }
            }
        }
        let vn = self.vis.len();
        if self.focus {
            ime_at(sbar.x + 36.0 * u + text_w(&self.query, 13.0 * u), sbar.y + sbar.h);
        }
        let pos = self.vis.iter().position(|i| *i == self.sel).unwrap_or(0);
        let step = |d: i32| -> usize { self.vis[(pos as i32 + d).rem_euclid(vn as i32) as usize] };
        let mut nsel = self.sel;
        let wheel = if crate::miniplayer::wants_wheel(music) { 0.0 } else { crate::gfx::ui::mouse_wheel().1 };
        if vn > 0 {
            if crate::gfx::keys::is_key_pressed(KeyCode::Up) || (!self.focus && crate::gfx::keys::is_key_pressed(KeyCode::F)) || wheel > 0.0 {
                nsel = step(-1);
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Down) || (!self.focus && crate::gfx::keys::is_key_pressed(KeyCode::J)) || wheel < 0.0 {
                nsel = step(1);
            }
            if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::R) {
                nsel = self.vis[((get_time() * 997.0) as usize) % vn];
            }
        }
        self.sel = nsel;
        if !self.focus {
            if crate::gfx::keys::is_key_pressed(KeyCode::Tab) {
                self.tab = 1 - self.tab;
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Left) || crate::gfx::keys::is_key_pressed(KeyCode::S) {
                self.diff = self.diff.saturating_sub(1);
            }
            if crate::gfx::keys::is_key_pressed(KeyCode::Right) || crate::gfx::keys::is_key_pressed(KeyCode::L) {
                self.diff = (self.diff + 1).min(songs[self.sel].diffs.len() - 1);
            }
        }
        if self.sel != prev.0 {
            self.change = 1.0;
        }
        if !self.focus && !typing_at_start && (crate::gfx::keys::is_key_pressed(KeyCode::Enter) || crate::gfx::keys::is_key_pressed(KeyCode::Space)) && vn > 0 {
            go = self.start(songs);
        }
        // オプション (キー)
        self.note.1 = (self.note.1 - dt).max(0.0);
        if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::N) && self.edit {
            go = self.add_song();
        }
        if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::E) && self.edit {
            self.export(songs);
        }
        if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::Delete) && self.edit {
            self.ask_delete(songs);
        }
        if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::O) && !self.edit {
            go = Some(Go::Settings(Some(self.sel)));
        }
        if !self.focus && crate::gfx::keys::is_key_pressed(KeyCode::Escape) {
            if self.query.is_empty() {
                go = Some(Go::Title);
            } else {
                self.query.clear();
            }
        }

        // 並び替え・グループのチップ (クリックで次へ、右クリックで前へ)
        {
            let chips = self.chip_rects(w, h);
            let (lc, rc) = (crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left), crate::gfx::ui::is_mouse_button_pressed(MouseButton::Right));
            for i in 0..2 {
                if (lc || rc) && chips[i].contains(m) {
                    let d = if rc { -1 } else { 1 };
                    if i == 0 {
                        self.sort = (self.sort as i32 + SORTS.len() as i32 + d) as usize % SORTS.len();
                    } else {
                        self.group = (self.group as i32 + GROUPS.len() as i32 + d) as usize % GROUPS.len();
                    }
                }
            }
        }
        // クリック
        if crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left) {
            // 難易度の行が先 (となりの曲のカードと重なっても、行のクリックを優先する)
            let mut row_hit = false;
            for p in 0..self.vis.len() {
                let i = self.vis[p];
                let (x, y, off, _) = self.card_geom(p, w, h);
                if off.abs() < 0.5 && i == self.sel {
                    for k in 0..songs[i].diffs.len() {
                        let ry = y + 64.0 * u + 6.0 * u + k as f32 * 34.0 * u;
                        if Rect::new(x + 30.0 * u, ry, 810.0 * u, 30.0 * u).contains(m) {
                            row_hit = true;
                        }
                    }
                }
            }
            for p in 0..self.vis.len() {
                let i = self.vis[p];
                let (x, y, off, _) = self.card_geom(p, w, h);
                if !row_hit && Rect::new(x, y, 840.0 * u, 64.0 * u).contains(m) {
                    if i == self.sel {
                        go = self.start(songs);
                    } else {
                        self.sel = i;
                        self.change = 1.0;
                    }
                }
                if off.abs() < 0.5 && i == self.sel {
                    for k in 0..songs[i].diffs.len() {
                        let ry = y + 64.0 * u + 6.0 * u + k as f32 * 34.0 * u;
                        if Rect::new(x + 30.0 * u, ry, 810.0 * u, 30.0 * u).contains(m) {
                            if self.diff == k {
                                go = self.start(songs);
                            }
                            self.diff = k;
                        }
                    }
                }
            }
            if Rect::new(14.0 * u, h - 50.0 * u, 164.0 * u, 42.0 * u).contains(m) {
                go = Some(Go::Title);
            }
            // 下のタブ (ランダム / オプション・新曲)
            for (lab, _, r) in self.bottom_tabs(w, h) {
                if r.contains(m) {
                    match lab {
                        "エクスポート" => self.export(songs),
                        "ランダム" => {
                            if !self.vis.is_empty() {
                                self.sel = self.vis[((get_time() * 997.0) as usize) % self.vis.len()];
                            }
                        }
                        "新曲" => go = self.add_song(),
                        "取り込み" => go = self.import_files(),
                        "削除" => self.ask_delete(songs),
                        _ => go = Some(Go::Settings(Some(self.sel))),
                    }
                }
            }
            if self.play_rect(w, h).contains(m) && !self.vis.is_empty() {
                go = self.start(songs);
            }
        }

        let song = &songs[self.sel];
        self.diff = self.diff.min(song.diffs.len() - 1);
        if self.diff != self.last_diff {
            self.last_diff = self.diff;
            if self.intro > 0.6 {
                crate::sfx::play("select-difficulty");
            }
        }
        let col = hex(song.color, 1.0);

        // ---- draw
        // 選曲が落ち着いたらプレビュー再生 (早送りでスクロール中は鳴らさない)
        if self.sel != self.last_sel {
            self.last_sel = self.sel;
            self.since = 0.0;
            crate::sfx::play("menuclick");
        }
        self.since += dt;
        if self.since > 0.25 {
            music.play(songs, self.sel);
        }
        let (beat, bidx) = match music.pos() {
            Some(p) if music.current() == Some(self.sel) => crate::music::beat_info(song, p, t),
            _ => (pulse(t, song.bpm as f64), (t * song.bpm as f64 / 60.0) as i32),
        };
        // 本物のスペクトラム: 流れている曲の、いまの位置を FFT する
        let mut raw = [0.0f32; 44];
        let live = match music.pos() {
            Some(p) if music.current() == Some(self.sel) && music.is_playing() => crate::spectrum::bands(song, p, &mut raw),
            _ => false,
        };
        for i in 0..44 {
            let target = if live { raw[i] } else { 0.0 };
            let rate = if target > self.spec[i] { 28.0 } else { 7.0 };
            self.spec[i] = damp(self.spec[i], target, rate, dt);
        }
        background(t, beat, col);
        // 選曲中の曲のカバー画像を、うっすら背景に敷く (曲が変わるとクロスフェード)
        if self.cover_cur != self.sel {
            self.cover_prev = Some(self.cover_cur);
            self.cover_cur = self.sel;
            self.cfade = 0.0;
        }
        self.cfade = damp(self.cfade, 1.0, 5.0, dt);
        let ci = self.intro.min(1.0);
        // 選曲中のカバー絵を大きく明るく見せる (osu! と同じ)。曲の拍でゆっくり拡大し、マウスで少しずれる (視差)
        let (mx0, my0) = crate::gfx::ui::mouse_position();
        let pk = if crate::settings::get().parallax { 1.0 } else { 0.0 };
        let par = vec2((mx0 / w - 0.5) * -18.0 * u * pk, (my0 / h - 0.5) * -10.0 * u * pk);
        let zoom = 1.04;
        for (idx, fa) in [(self.cover_prev, 1.0 - self.cfade), (Some(self.cover_cur), self.cfade)] {
            if let Some(tex) = idx.and_then(|i| crate::data::cover_full(&songs[i])) {
                let (dw, dh) = (w * zoom, h * zoom);
                draw_cover(&tex, (w - dw) * 0.5 + par.x, (h - dh) * 0.5 + par.y, dw, dh, Color::new(0.92, 0.92, 0.97, 0.92 * fa * ci));
            }
        }
        // 左を暗くして文字を読みやすくする (右の絵は明るいまま)。上下にもうっすら影
        grad_rect_h(0.0, 0.0, w * 0.66, h, hex(0x0a0510, 0.84), hex(0x0a0510, 0.0));
        grad_rect(0.0, 0.0, w, h * 0.2, hex(0x0a0510, 0.55), hex(0x0a0510, 0.0));
        grad_rect(0.0, h * 0.74, w, h * 0.26, hex(0x0a0510, 0.0), hex(0x0a0510, 0.78));
        if crate::settings::get().visualizer {
            self.draw_visualizer(w, h, t, beat, col);
        }

        // ポップちゃん (左の空き地に座る)
        let (hop, sc, tilt) = crate::music::bounce(beat, bidx);
        let bob = -hop * 16.0 * u;
        let chh = 300.0 * u;
        draw_img(TEX_CHIBI, w * 0.46, h - 70.0 * u - chh * 0.5 + bob + 16.0 * u, chh * sc, tilt * 1.4, hex(0xffffff, 0.95 * self.intro.min(1.0)));

        // 曲リスト (奥から手前の順)
        let mut order: Vec<usize> = (0..self.vis.len()).collect();
        order.sort_by(|a, b| {
            let da = self.card_geom(*a, w, h).2.abs();
            let db = self.card_geom(*b, w, h).2.abs();
            db.partial_cmp(&da).unwrap()
        });
        for p in order {
            self.draw_card(p, &songs[self.vis[p]], w, h, t, beat);
        }
        self.draw_scrollbar(w, h);

        // 検索・フィルタ (カードの上に重なる)
        self.draw_filters(w, h, songs.len(), t);
        self.draw_info(song, w, h, t, beat, dt);
        self.draw_bottom(w, h, t, beat);
        toolbar(t, if self.edit { "譜面作成 - 編集する曲を選んでください" } else { "曲選択" });
        crate::miniplayer::bar(music, songs);

        if let Some((_, st)) = &mut self.creating {
            if *st == 1 {
                draw_loading("新曲を作っています", 0.92, 1.0);
                *st = 2;
            }
        }
        if let Some(g) = self.draw_confirm(songs, w, h) {
            go = Some(g);
        }
        match &go {
            Some(Go::Play(..)) | Some(Go::Edit(..)) => crate::sfx::play("menu-play-click"),
            Some(Go::Title) => crate::sfx::play("back-button-click"),
            Some(Go::Settings(_)) => crate::sfx::play("menu-options-click"),
            _ => {}
        }
        go
    }

    fn draw_card(&self, p: usize, s: &Song, w: f32, h: f32, t: f64, beat: f32) {
        let u = h / 720.0;
        let (x, y, off, near) = self.card_geom(p, w, h);
        let top = 160.0 * u;
        let a = (1.0 - off.abs() / 6.0).clamp(0.0, 1.0).min(((y - top + 60.0 * u) / (60.0 * u)).clamp(0.0, 1.0)) * self.intro.min(1.0);
        if a <= 0.01 {
            return;
        }
        let cw = 840.0 * u;
        let ch = 64.0 * u;
        let sk = 12.0 * u;
        let c1 = hex(s.color, 1.0);
        let c2 = mix(c1, hex(CYAN, 1.0), 0.5);
        let dark = hex(0x16101e, 1.0);
        let sat = 0.55 + 0.45 * near;

        // 選択中は曲のカラーの光をまとう (拍に合わせて少し強まる)
        if near > 0.01 {
            for g in 1..=4 {
                let gg = g as f32 * 3.0 * u;
                slant(x - gg, y - gg, cw + gg * 2.0, ch + gg * 2.0, sk, with_a(c1, 0.07 * near * a * (1.0 + 0.7 * beat)));
            }
        }
        // 地: 左は暗く、右へ曲の色
        slant_grad(x, y, cw, ch, sk, with_a(dark, 0.92 * a), with_a(mix(dark, mix(c1, c2, 0.5), sat * 0.9), (0.9 + 0.1 * near) * a));
        // カバー画像 (その曲自身の絵があるときだけ。右へ向かって明るく)
        if let Some(tex) = &s.cover {
            let bright = 0.78 + 0.22 * near;
            slant_cover(tex, x, y, cw, ch, sk, &|px, _| {
                let tx = (px - x) / cw;
                let k = (0.12 + 0.88 * smooth((tx - 0.2) / 0.5)) * bright;
                Color::new(k, k, k, (0.45 + 0.55 * smooth((tx - 0.08) / 0.3)) * a)
            });
        }
        // 縁と、左の色帯 (曲の色)
        slant_outline(x, y, cw, ch, sk, 1.0 + near * 1.6, hex(0xffffff, (0.10 + 0.8 * near) * a));
        draw_line(x + sk + 1.5, y + 1.0, x + 1.5, y + ch - 1.0, 4.0 * u, with_a(c1, a));
        // 選択中の目印 (osu! と同じ小さな矢印)
        if near > 0.3 {
            icon_back(x - 4.0 * u, y + ch * 0.5, 6.0 * u, hex(0xffffff, near * a));
        }

        // 文字 (影つき)
        let tx = x + sk + 18.0 * u;
        let tmax = (w - tx - 60.0 * u).min(cw - 110.0 * u).max(120.0 * u);
        text_fit_l(&s.title, tx + 1.0 * u, y + 25.0 * u + 1.0 * u, 16.5 * u, tmax, hex(0x000000, 0.5 * a));
        text_fit_l(&s.title, tx, y + 25.0 * u, 16.5 * u, tmax, hex(0xffffff, a));
        text_fit_l(&s.artist, tx, y + 41.0 * u, 11.5 * u, tmax, hex(0xffffff, 0.8 * a));
        // グループ名のタグ (右上)
        if let Some(gl) = group_label(s, self.group) {
            let gw = text_w(&gl, 10.0 * u) + 22.0 * u;
            let gx = x + 650.0 * u - gw;
            slant(gx, y + 8.0 * u, gw, 17.0 * u, 5.0 * u, hex(0x000000, 0.55 * a));
            text_c(&gl, gx + gw * 0.5 + 2.0 * u, y + 20.0 * u, 10.0 * u, hex(0xffffff, 0.9 * a));
        }
        // 難易度の並び (レベルが高いほど背の高い縦棒) と、最高レベルの★
        let base = y + ch - 6.0 * u;
        for (k, d) in s.diffs.iter().enumerate() {
            let bh = (3.0 + d.level as f32 * 0.45) * u;
            slant(tx + k as f32 * 8.0 * u, base - bh, 6.0 * u, bh, 1.5 * u, hex(d.color, a));
        }
        if let Some(top_d) = s.diffs.iter().max_by_key(|d| d.level) {
            let px = tx + s.diffs.len() as f32 * 8.0 * u + 8.0 * u;
            slant(px, base - 12.0 * u, 34.0 * u, 12.0 * u, 3.0 * u, with_a(hex(top_d.color, 1.0), a));
            star(px + 11.0 * u, base - 6.0 * u, 3.6 * u, hex(0x2a1330, a));
            text_c(&top_d.level.to_string(), px + 23.0 * u, base - 2.2 * u, 9.5 * u, hex(0x2a1330, a));
        }

        // 展開する難易度リスト
        if near > 0.01 {
            let na = near * a;
            for (k, d) in s.diffs.iter().enumerate() {
                let ry = y + ch + 6.0 * u + k as f32 * 34.0 * u + (1.0 - near) * -10.0 * u;
                let rx = x + 30.0 * u;
                let rw = cw - 30.0 * u;
                let selk = (1.0 - (self.diff_x - k as f32).abs()).max(0.0);
                let dc = hex(d.color, 1.0);
                slant_grad(rx, ry, rw, 30.0 * u, 8.0 * u, with_a(mix(dark, dc, 0.18 + 0.5 * selk), 0.95 * na), with_a(mix(dark, c1, 0.2 + 0.4 * selk), 0.9 * na));
                if selk > 0.01 {
                    slant_outline(rx, ry, rw, 30.0 * u, 8.0 * u, 1.8, hex(0xffffff, selk * na));
                }
                slant(rx + 12.0 * u, ry + 6.0 * u, 46.0 * u, 18.0 * u, 4.0 * u, with_a(dc, na));
                star(rx + 26.0 * u, ry + 15.0 * u, 4.8 * u, hex(0x2a1330, na));
                text_c(&d.level.to_string(), rx + 44.0 * u, ry + 20.0 * u, 12.0 * u, hex(0x2a1330, na));
                text_l(d.name, rx + 70.0 * u, ry + 20.0 * u, 13.0 * u, hex(0xffffff, na));
                text_l(&format!("{} ノーツ", d.notes), rx + 170.0 * u, ry + 20.0 * u, 11.0 * u, hex(0xffffff, 0.65 * na));
                for sk2 in 0..d.level.min(16) {
                    star(rx + 270.0 * u + sk2 as f32 * 10.0 * u, ry + 15.0 * u, 3.6 * u, hex(NYELLOW, 0.85 * na));
                }
            }
        }
        let _ = t;
    }

    fn draw_filters(&self, w: f32, h: f32, total: usize, t: f64) {
        let u = h / 720.0;
        let x0 = w * 0.5;
        // 検索バー (osu! と同じ、ただの暗い板。フォーカス中だけ細い線)
        let sw = w - x0 - 16.0 * u;
        let (sy, sh) = (44.0 * u, 34.0 * u);
        draw_rectangle(x0, sy, sw, sh, hex(0x0c0812, 0.92));
        if self.focus {
            draw_rectangle_lines(x0, sy, sw, sh, 2.0, hex(NPINK, 0.9));
        }
        // 虫めがね
        let (ix, iy) = (x0 + 18.0 * u, sy + sh * 0.5 - 1.0 * u);
        draw_circle_lines(ix, iy, 5.0 * u, 1.6, hex(0xffffff, 0.55));
        draw_line(ix + 3.6 * u, iy + 3.6 * u, ix + 7.5 * u, iy + 7.5 * u, 1.8, hex(0xffffff, 0.55));
        let tx = x0 + 36.0 * u;
        let right = x0 + sw - 14.0 * u;
        let cnt = if self.query.is_empty() { format!("{} 曲", total) } else { format!("{} / {} 曲", self.vis.len(), total) };
        text_r(&cnt, right, sy + 21.0 * u, 11.0 * u, hex(NPINK, 0.95));
        let tmax = right - text_w(&cnt, 11.0 * u) - 16.0 - tx;
        let fs = 13.0 * u;
        if self.query.is_empty() {
            text_l(if self.focus { "曲名・アーティストを入力…" } else { "検索… ( / )" }, tx, sy + 22.0 * u, fs, hex(0xffffff, 0.4));
        } else {
            text_l(&fit_tail(&self.query, fs, tmax), tx, sy + 22.0 * u, fs, hex(0xffffff, 0.95));
        }
        if self.focus && (t * 2.0) as i64 % 2 == 0 {
            let shown = if self.query.is_empty() { String::new() } else { fit_tail(&self.query, fs, tmax) };
            draw_rectangle(tx + text_w(&shown, fs) + 2.0 * u, sy + 8.0 * u, 1.6, sh - 16.0 * u, hex(0xffffff, 0.9));
        }
        if self.vis.is_empty() {
            text_c("見つかりませんでした", x0 + sw * 0.5, h * 0.5, 16.0 * u, hex(0xffffff, 0.7));
        }
        // 並び替え・グループ (クリックで次へ、右クリックで前へ)
        let (mx, my) = crate::gfx::ui::mouse_position();
        for (i, (lab, val)) in [("並び替え", SORTS[self.sort]), ("グループ", GROUPS[self.group])].iter().enumerate() {
            let r = self.chip_rects(w, h)[i];
            let lw = text_w(lab, 11.5 * u) + 20.0 * u;
            let hot = r.contains(vec2(mx, my));
            slant(r.x, r.y, r.w, r.h, 6.0 * u, hex(if hot { 0x2a1f36 } else { 0x16101e }, 0.95));
            slant(r.x, r.y, lw, r.h, 6.0 * u, hex(0x2a1a33, 0.98));
            text_l(lab, r.x + 10.0 * u, r.y + 17.5 * u, 11.5 * u, hex(0xffffff, 0.85));
            text_l(val, r.x + lw + 10.0 * u, r.y + 17.5 * u, 11.5 * u, hex(NPINK, 1.0));
            draw_poly(r.x + r.w - 16.0 * u, r.y + 13.0 * u, 3, 4.0 * u, 90.0, hex(0xffffff, 0.55));
        }
    }

    fn draw_info(&mut self, s: &Song, w: f32, h: f32, t: f64, beat: f32, dt: f32) {
        let u = h / 720.0;
        let c = hex(s.color, 1.0);
        let d = &s.diffs[self.diff];
        let slide = self.change * 40.0 * u;
        let ia = smooth(self.intro);
        let ox = -(1.0 - ia) * 500.0 * u;
        let top = 34.0 * u;
        let pw = (w * 0.42).max(480.0 * u).min(w * 0.5 - 20.0 * u);
        let ph = 152.0 * u;
        let sk = 28.0 * u;

        // 情報パネル: 右の辺が斜め (osu! と同じ)
        skew_right(-10.0 * u + ox, top, pw + 10.0 * u, ph, sk, hex(0x0a0510, 0.84), hex(0x0a0510, 0.66));
        skew_right(-10.0 * u + ox, top, pw + 10.0 * u, ph, sk, with_a(c, 0.20), with_a(c, 0.0));
        draw_line(pw + ox, top, pw - sk + ox, top + ph, 2.0, hex(NPINK, 0.7));

        let x = 22.0 * u + ox;
        let tw = pw - sk - 50.0 * u;
        badge("LOCAL", x, top + 10.0 * u, 9.0 * u, hex(NMINT, 0.95), hex(0x12301f, 1.0));
        text_fit_l(&s.title, x + slide, top + 52.0 * u, 20.0 * u, tw, hex(0xffffff, 1.0));
        text_fit_l(&s.artist, x + slide * 1.4, top + 70.0 * u, 12.5 * u, tw, hex(0xffffff, 0.8));
        // 統計行
        let stats = [format!("{} BPM", s.bpm), format!("長さ {}", fmt_len(s.end.map(|e| e as u32).unwrap_or(s.len_s))), format!("ベスト {}", if d.best > 0 { format!("{:07}", d.best) } else { "-------".into() })];
        let mut sx = x;
        for st in &stats {
            text_l(st, sx + slide * 1.8, top + 90.0 * u, 11.5 * u, hex(NPINK, 0.95));
            sx += text_w(st, 11.5 * u) + 18.0 * u;
        }
        // 難易度ピル + 作者
        let dc = hex(d.color, 1.0);
        slant(x, top + 100.0 * u, 54.0 * u, 18.0 * u, 5.0 * u, dc);
        star(x + 15.0 * u, top + 109.0 * u, 4.8 * u, hex(0x2a1330, 1.0));
        text_l(&d.level.to_string(), x + 25.0 * u, top + 113.0 * u, 12.0 * u, hex(0x2a1330, 1.0));
        text_fit_l(&format!("{}  mapped by {}", d.name, s.charter), x + 64.0 * u, top + 113.0 * u, 11.5 * u, tw - 64.0 * u, hex(0xffffff, 0.8));

        // ゲージ
        let vals = [
            ("ノーツ", d.notes.to_string(), (d.notes as f32 / 1700.0).min(1.0), CYAN),
            ("サイド", (d.notes / 9).to_string(), (d.notes as f32 / 9.0 / 190.0).min(1.0), NVIOLET),
            ("回転", (d.notes / 25).to_string(), (d.notes as f32 / 25.0 / 70.0).min(1.0), NPINK),
            ("スピード", format!("{:.1}", s.bpm as f32 / 20.0), ((s.bpm as f32 - 100.0) / 100.0).clamp(0.05, 1.0), NYELLOW),
        ];
        let gw = (pw - sk - 30.0 * u) / 4.0;
        for (i, (lab, val, target, gc)) in vals.iter().enumerate() {
            self.gauges[i] = damp(self.gauges[i], *target, 9.0, dt);
            let gx = x + i as f32 * gw;
            text_l(lab, gx, top + 138.0 * u, 9.5 * u, hex(0xffffff, 0.6));
            text_l(val, gx + text_w(lab, 9.5 * u) + 5.0 * u, top + 138.0 * u, 11.5 * u, hex(0xffffff, 1.0));
            draw_rectangle(gx, top + 143.0 * u, gw - 12.0 * u, 3.0 * u, hex(0xffffff, 0.14));
            draw_rectangle(gx, top + 143.0 * u, ((gw - 12.0 * u) * self.gauges[i]).max(3.0 * u), 3.0 * u, hex(*gc, 1.0));
        }

        // タブ (クリックでも切り替え)
        let ty = top + ph + 12.0 * u;
        let tabs = ["詳細", "ランキング"];
        let (mx, my) = crate::gfx::ui::mouse_position();
        let click = crate::gfx::ui::is_mouse_button_pressed(MouseButton::Left);
        let mut tx = x;
        let mut tabpos = Vec::new();
        for (i, lab) in tabs.iter().enumerate() {
            let tw2 = text_w(lab, 13.0 * u);
            let hover = Rect::new(tx - 8.0 * u, ty - 4.0 * u, tw2 + 16.0 * u, 28.0 * u).contains(vec2(mx, my));
            if hover && click {
                self.tab = i;
            }
            let act = if self.tab == i { 1.0 } else if hover { 0.8 } else { 0.5 };
            text_l(lab, tx, ty + 14.0 * u, 13.0 * u, hex(0xffffff, act));
            tabpos.push((tx, tw2));
            tx += tw2 + 30.0 * u;
        }
        let f = self.tab_x;
        let ux = tabpos[0].0 + (tabpos[1].0 - tabpos[0].0) * f;
        let uw = tabpos[0].1 + (tabpos[1].1 - tabpos[0].1) * f;
        draw_rectangle(ux, ty + 21.0 * u, uw, 2.0, hex(NPINK, 1.0));

        // 本体
        let by = ty + 36.0 * u;
        let lw = (pw - 30.0 * u).min(w * 0.44);
        let a = ia * (1.0 - self.change * 0.6);
        if self.tab == 1 {
            // ランキング (いまはモック。自分のベストがあれば Guest として混ぜる)
            let rows = mock_rank(&s.title, self.diff, d.level as u32, d.best);
            for (r, (name, score, combo, acc, me)) in rows.iter().enumerate() {
                let ry = by + r as f32 * 31.0 * u;
                let rc = [NYELLOW, 0xd8dee9, 0xe0a070, NVIOLET, CYAN, NMINT][r.min(5)];
                skew_right(x - 6.0 * u, ry, lw, 27.0 * u, 8.0 * u, hex(if *me { 0x3a1636 } else { 0x0a0510 }, 0.86 * a), hex(0x0a0510, 0.4 * a));
                if *me {
                    draw_line(x - 6.0 * u + lw, ry, x - 6.0 * u + lw - 8.0 * u, ry + 27.0 * u, 1.6, hex(NPINK, 0.8 * a));
                }
                draw_circle(x + 12.0 * u, ry + 13.5 * u, 8.5 * u, hex(rc, a));
                text_c(&(r + 1).to_string(), x + 12.0 * u, ry + 18.0 * u, 11.0 * u, hex(0x2a1330, a));
                text_l(name, x + 32.0 * u, ry + 18.0 * u, 12.5 * u, hex(0xffffff, a));
                text_l(&format!("{:07}", score), x + 130.0 * u, ry + 18.0 * u, 13.0 * u, hex(0xffffff, a));
                text_r(&format!("x{}  {:.2}%", combo, acc), x - 6.0 * u + lw - 18.0 * u, ry + 18.0 * u, 11.0 * u, hex(CYAN, 0.9 * a));
            }
            text_l("※ ランキングは見本です", x, by + rows.len() as f32 * 31.0 * u + 14.0 * u, 10.0 * u, hex(0xffffff, 0.35 * a));
        } else {
            let rows = [("ノーツ", d.notes.to_string()), ("サイドノーツ", (d.notes / 9).to_string()), ("カメラ回転", (d.notes / 25).to_string()), ("最大コンボ", d.notes.to_string()), ("BPM", s.bpm.to_string()), ("譜面作者", s.charter.clone())];
            for (r, (lab, v)) in rows.iter().enumerate() {
                let ry = by + r as f32 * 27.0 * u;
                text_l(lab, x, ry + 17.0 * u, 12.0 * u, hex(0xffffff, 0.7 * a));
                text_r(v, x + lw * 0.7, ry + 17.0 * u, 13.0 * u, hex(0xffffff, a));
                draw_rectangle(x, ry + 23.0 * u, lw * 0.7, 1.0, hex(0xffffff, 0.12 * a));
            }
        }
        let _ = (t, beat);
    }

    /// 下の段のボタンの位置: (名前, 色, 矩形)
    fn bottom_tabs(&self, w: f32, h: f32) -> Vec<(&'static str, u32, Rect)> {
        let u = h / 720.0;
        let _ = w;
        let list: Vec<(&'static str, u32)> = if self.edit { vec![("エクスポート", CYAN), ("新曲", NMINT), ("取り込み", 0x8fd4ff), ("削除", 0xff5d73)] } else { vec![("ランダム", CYAN), ("オプション", NVIOLET), ("取り込み", 0x8fd4ff)] };
        let mut x = 188.0 * u;
        let mut v = Vec::new();
        for (lab, c) in list {
            let bw = text_w(lab, 11.5 * u) + 62.0 * u;
            v.push((lab, c, Rect::new(x, h - 50.0 * u, bw, 46.0 * u)));
            x += bw + 4.0 * u;
        }
        v
    }

    fn play_rect(&self, w: f32, h: f32) -> Rect {
        let u = h / 720.0;
        Rect::new(w - 214.0 * u, h - 50.0 * u, 198.0 * u, 42.0 * u)
    }

    fn draw_bottom(&self, w: f32, h: f32, t: f64, beat: f32) {
        let u = h / 720.0;
        let bh = 56.0 * u;
        let (mx, my) = crate::gfx::ui::mouse_position();
        let m = vec2(mx, my);
        grad_rect(0.0, h - bh, w, bh, hex(0x0a0510, 0.92), hex(0x0a0510, 0.98));
        draw_rectangle(0.0, h - bh, w, 1.5, hex(NPINK, 0.5));

        // もどる (斜め)
        let back = Rect::new(14.0 * u, h - 50.0 * u, 164.0 * u, 42.0 * u);
        let bh_ = back.contains(m);
        slant_grad(back.x, back.y, back.w, back.h, 12.0 * u, hex(if bh_ { 0xff8cba } else { NPINK }, 1.0), hex(0xd24a93, 1.0));
        icon_back(back.x + 36.0 * u, back.y + back.h * 0.5, 8.0 * u, WHITE);
        text_l("もどる", back.x + 56.0 * u, back.y + 26.0 * u, 13.0 * u, WHITE);

        // 下のタブ: 斜めの板 + アイコン + 小さい文字 + 色の下線
        for (lab, c, r) in self.bottom_tabs(w, h) {
            let hot = r.contains(m);
            slant(r.x, r.y, r.w, r.h, 10.0 * u, hex(if hot { 0x3a2644 } else { 0x2a1a33 }, 0.95));
            draw_rectangle(r.x + 6.0 * u, r.y + r.h - 3.0 * u, r.w - 22.0 * u, 3.0 * u, hex(c, 1.0));
            let (ix, iy) = (r.x + 28.0 * u, r.y + r.h * 0.5 - 2.0 * u);
            let ic = hex(c, 1.0);
            match lab {
                "ランダム" => icon_shuffle(ix, iy, 8.0 * u, ic),
                "エクスポート" => icon_export(ix, iy, 8.0 * u, ic),
                "新曲" => icon_plus(ix, iy, 8.0 * u, ic),
                "取り込み" => icon_import(ix, iy, 8.0 * u, ic),
                "削除" => icon_trash(ix, iy, 8.0 * u, ic),
                _ => icon_gear(ix, iy, 8.0 * u, ic),
            }
            text_l(lab, r.x + 46.0 * u, r.y + 26.0 * u, 11.5 * u, hex(0xffffff, 0.95));
        }
        let hx = self.bottom_tabs(w, h).last().map(|(_, _, r)| r.x + r.w).unwrap_or(300.0 * u) + 22.0 * u;
        text_l(if self.edit { "F/J 曲   S/L 難易度   E 書き出し   N 新曲   Del 削除   / 検索" } else { "F/J 曲   S/L 難易度   Tab 切替   / 検索" }, hx, h - 22.0 * u, 11.0 * u, hex(0xffffff, 0.4));
        if self.note.1 > 0.0 {
            let a = self.note.1.min(1.0);
            let tw = text_w(&self.note.0, 14.0 * u) + 36.0 * u;
            slant(w * 0.5 - tw * 0.5, h - 118.0 * u, tw, 34.0 * u, 8.0 * u, hex(0x1b1322, 0.95 * a));
            text_c(&self.note.0, w * 0.5, h - 96.0 * u, 14.0 * u, hex(0xffffff, a));
        }

        // あそぶ: 斜めのグラデーションボタン (再生アイコン + 小さい文字 + キー表示)
        let pr = self.play_rect(w, h);
        let pk = beat * 2.0 * u;
        let hot = pr.contains(m);
        slant_grad(pr.x - pk, pr.y - pk * 0.5, pr.w + pk * 2.0, pr.h + pk, 14.0 * u, hex(if hot { 0xff8cba } else { NPINK }, 1.0), hex(NVIOLET, 1.0));
        slant_outline(pr.x - pk, pr.y - pk * 0.5, pr.w + pk * 2.0, pr.h + pk, 14.0 * u, 1.4, hex(0xffffff, 0.7));
        let (ix, iy) = (pr.x + 40.0 * u, pr.y + pr.h * 0.5);
        draw_circle(ix, iy, 12.0 * u, hex(0xffffff, 0.95));
        icon_play(ix + 1.0 * u, iy, 8.0 * u, hex(0x4a2a6a, 1.0));
        text_l(if self.edit { "EDIT" } else { "PLAY" }, pr.x + 66.0 * u, pr.y + 26.0 * u, 15.0 * u, hex(0x2a1330, 1.0));
        let kw = text_w("SPACE", 9.0 * u) + 12.0 * u;
        slant(pr.x + pr.w - kw - 22.0 * u, pr.y + 13.0 * u, kw, 16.0 * u, 4.0 * u, hex(0x2a1330, 0.45));
        text_c("SPACE", pr.x + pr.w - kw * 0.5 - 22.0 * u, pr.y + 25.0 * u, 9.0 * u, hex(0xffffff, 0.95));
        let _ = t;
    }
}

/// ランキングの見本 (モック): (名前, スコア, コンボ, 精度, 自分か)。曲と難易度で固定の値。自分のベストがあれば Guest として混ぜる
fn mock_rank(title: &str, diff: usize, level: u32, best: u32) -> Vec<(String, u32, u32, f32, bool)> {
    let seed = title.bytes().fold(diff as u32 * 7919 + 13, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let names = ["popchan", "n0ise", "kernel", "loli", "mochi", "aqua", "nyan", "sora"];
    let mut rows = Vec::new();
    let top = 985_000u32.saturating_sub(level * 2_300 + seed % 9_000);
    for r in 0..5u32 {
        let score = top.saturating_sub(r * (7_000 + (seed >> (r + 3)) % 9_000));
        let name = names[((seed >> r) as usize + r as usize * 3) % names.len()];
        rows.push((name.to_string(), score, 900u32.saturating_sub(r * 6 + seed % 17), 99.4 - r as f32 * 1.3, false));
    }
    if best > 0 {
        rows.push(("Guest".to_string(), best, 0, (best as f32 / 10_000.0).min(100.0), true));
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        rows.truncate(6);
    }
    rows
}

impl Select {
    /// 選択中の曲・難易度をエディタで開く。デモ曲は保存先がないので開けない
    fn open_editor(&mut self, songs: &[Song]) -> Option<Go> {
        if songs[self.sel].bundle.is_none() {
            self.note = ("デモ曲は編集できません (scores フォルダの .kawaiicy を選んでください)".to_string(), 3.0);
            return None;
        }
        Some(Go::Edit(self.sel, self.diff))
    }
}

impl Select {
    /// 譜面作成の曲選択 (見た目は同じで、決定するとエディタが開く)
    pub fn new_edit(sel: usize, n: usize) -> Self {
        let mut s = Select::new(sel, n);
        s.edit = true;
        s
    }

    /// 決定: 通常はプレイ、譜面作成モードならエディタ
    fn start(&mut self, songs: &[Song]) -> Option<Go> {
        if self.edit {
            self.open_editor(songs)
        } else {
            Some(Go::Play(self.sel, self.diff))
        }
    }
}

impl Select {
    /// 選んでいる曲の .kawaiicy を、好きな場所へ書き出す (配布・バックアップ用)
    fn export(&mut self, songs: &[Song]) {
        let Some(src) = songs.get(self.sel).and_then(|s| s.bundle.clone()) else {
            self.note = ("デモ曲は書き出せません (scores フォルダの .kawaiicy を選んでください)".to_string(), 3.0);
            return;
        };
        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "song.kawaiicy".into());
        let dest = crate::display::with_window_out_of_the_way(|| {
            rfd::FileDialog::new().set_title("譜面を書き出す (.kawaiicy)").set_file_name(&name).add_filter("kawaiicy", &["kawaiicy"]).save_file()
        });
        let Some(mut dest) = dest else { return };
        if dest.extension().is_none() {
            dest.set_extension("kawaiicy");
        }
        if dest == src {
            self.note = ("同じ場所には書き出せません".to_string(), 3.0);
            return;
        }
        self.note = match std::fs::copy(&src, &dest) {
            Ok(_) => (format!("書き出しました: {}", dest.display()), 4.0),
            Err(e) => (format!("書き出せませんでした: {}", e), 4.0),
        };
    }
}

impl Select {
    /// 新曲を追加: 音声・動画ファイルを選ぶと、空の譜面入りの .kawaiicy を作ってエディタで開く
    fn add_song(&mut self) -> Option<Go> {
        // ファイルを選ぶ。作成 (zip を書く) は重いので、次のフレームまで待って「作っています」を先に見せる
        if let Some(m) = crate::newsong::pick_media() {
            self.creating = Some((m, 1));
        }
        None
    }
}

impl Select {
    /// 拍に合わせて跳ねる、スペクトラム風のバー (左下。osu! のビジュアライザーのイメージ)
    fn draw_visualizer(&self, w: f32, h: f32, _t: f64, _beat: f32, col: Color) {
        let u = h / 720.0;
        let base = h - 74.0 * u;
        let n = 44;
        let span = w * 0.44;
        let a = self.intro.min(1.0);
        for i in 0..n {
            let f = i as f32 / n as f32;
            let bh = (4.0 + 92.0 * self.spec[i].powf(1.35)) * u;
            let x = span * f + 10.0 * u;
            let c = mix(hex(NPINK, 1.0), mix(hex(CYAN, 1.0), col, 0.4), f);
            rrect(x, base - bh, 6.0 * u, bh, 3.0 * u, with_a(c, 0.32 * a));
        }
    }

    /// 右端のスクロール位置の目印 (曲が多いときの手がかり)
    fn draw_scrollbar(&self, w: f32, h: f32) {
        let u = h / 720.0;
        let (top, bottom) = (190.0 * u, h - 90.0 * u);
        let hh = bottom - top;
        let n = self.n.max(1) as f32;
        let th = (hh / n).max(36.0 * u);
        let y = top + (hh - th) * (self.scroll / n).clamp(0.0, 1.0);
        rrect(w - 12.0 * u, top, 5.0 * u, hh, 2.5 * u, hex(0xffffff, 0.10));
        rrect(w - 12.0 * u, y, 5.0 * u, th, 2.5 * u, hex(NPINK, 0.85));
    }
}

const SORTS: [&str; 5] = ["タイトル", "アーティスト", "BPM", "長さ", "難易度"];
const GROUPS: [&str; 4] = ["なし", "アーティスト", "難易度", "BPM"];

fn max_level(s: &Song) -> u32 {
    s.diffs.iter().map(|d| d.level as u32).max().unwrap_or(0)
}

fn level_band(s: &Song) -> usize {
    match max_level(s) {
        0..=5 => 0,
        6..=10 => 1,
        _ => 2,
    }
}

fn bpm_band(s: &Song) -> usize {
    match s.bpm as u32 {
        0..=109 => 0,
        110..=139 => 1,
        140..=169 => 2,
        _ => 3,
    }
}

/// グループの並び順の鍵 (同じグループが連続するように)
fn group_key(s: &Song, g: usize) -> String {
    match g {
        1 => s.artist.to_lowercase(),
        2 => format!("{}", level_band(s)),
        3 => format!("{}", bpm_band(s)),
        _ => String::new(),
    }
}

/// カードに出すグループ名
fn group_label(s: &Song, g: usize) -> Option<String> {
    match g {
        1 => Some(s.artist.clone()),
        2 => Some(["★ 1〜5", "★ 6〜10", "★ 11〜"][level_band(s)].to_string()),
        3 => Some(["〜109 BPM", "110〜139 BPM", "140〜169 BPM", "170 BPM〜"][bpm_band(s)].to_string()),
        _ => None,
    }
}

fn sort_cmp(a: &Song, b: &Song, sort: usize) -> std::cmp::Ordering {
    let len = |s: &Song| s.end.map(|e| e as u32).unwrap_or(s.len_s);
    match sort {
        1 => a.artist.to_lowercase().cmp(&b.artist.to_lowercase()).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        2 => (a.bpm as u32).cmp(&(b.bpm as u32)).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        3 => len(a).cmp(&len(b)),
        4 => max_level(a).cmp(&max_level(b)).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        _ => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
    }
}

impl Select {
    /// 並び替え・グループのチップの位置 (描画とクリックで同じ位置を使う)
    fn chip_rects(&self, w: f32, h: f32) -> [Rect; 2] {
        let u = h / 720.0;
        let mut x = w * 0.5;
        let mut out = [Rect::new(0.0, 0.0, 0.0, 0.0); 2];
        for (i, (lab, val)) in [("並び替え", SORTS[self.sort]), ("グループ", GROUPS[self.group])].iter().enumerate() {
            let lw = text_w(lab, 11.5 * u) + 20.0 * u;
            let vw = text_w(val, 11.5 * u) + 36.0 * u;
            out[i] = Rect::new(x, 88.0 * u, lw + vw, 26.0 * u);
            x += lw + vw + 8.0 * u;
        }
        out
    }
}

impl Select {
    /// 譜面 (.kawaiicy) を取り込む: ファイルを選ぶ → scores フォルダへコピー → 読み直して、その曲を選ぶ
    fn import_files(&mut self) -> Option<Go> {
        let files = crate::library::pick_dialog()?;
        crate::library::start_import(files, self.edit);
        None
    }

    /// 削除の確認を出す (デモ曲は消せない)
    fn ask_delete(&mut self, songs: &[Song]) {
        match songs.get(self.sel) {
            Some(s) if s.bundle.is_some() => self.confirm = Some(self.sel),
            _ => self.note = ("デモ曲は削除できません".to_string(), 3.0),
        }
    }

    /// 削除の確認ダイアログ。決まったら Some(Go) を返す
    fn draw_confirm(&mut self, songs: &[Song], w: f32, h: f32) -> Option<Go> {
        let idx = self.confirm?;
        let u = h / 720.0;
        let Some(song) = songs.get(idx) else {
            self.confirm = None;
            return None;
        };
        let (mx, my) = macroquad::prelude::mouse_position();
        let m = vec2(mx, my);
        draw_rectangle(0.0, 0.0, w, h, hex(0x05030a, 0.7));
        let (dw, dh) = (520.0 * u, 210.0 * u);
        let (dx, dy) = ((w - dw) * 0.5, (h - dh) * 0.5);
        slant(dx, dy, dw, dh, 14.0 * u, hex(0x150b1c, 0.99));
        slant_outline(dx, dy, dw, dh, 14.0 * u, 1.4, hex(0xff5d73, 0.9));
        draw_rectangle(dx + 14.0 * u, dy, 120.0 * u, 3.0 * u, hex(0xff5d73, 1.0));
        icon_trash(dx + 40.0 * u, dy + 40.0 * u, 9.0 * u, hex(0xff5d73, 1.0));
        text_l("この曲を削除しますか？", dx + 62.0 * u, dy + 46.0 * u, 17.0 * u, WHITE);
        text_c(&fit_text(&song.title, 15.0 * u, dw - 80.0 * u), dx + dw * 0.5, dy + 92.0 * u, 15.0 * u, hex(0xffffff, 0.95));
        text_c("ごみ箱に移します (あとで元に戻せます)", dx + dw * 0.5, dy + 118.0 * u, 11.0 * u, hex(0xffffff, 0.55));
        let yes = Rect::new(dx + dw * 0.5 - 190.0 * u, dy + dh - 62.0 * u, 180.0 * u, 38.0 * u);
        let no = Rect::new(dx + dw * 0.5 + 10.0 * u, dy + dh - 62.0 * u, 180.0 * u, 38.0 * u);
        slant_grad(yes.x, yes.y, yes.w, yes.h, 10.0 * u, hex(if yes.contains(m) { 0xff8a9a } else { 0xff5d73 }, 1.0), hex(0xb02a4a, 1.0));
        text_c("削除する  [Y]", yes.x + yes.w * 0.5, yes.y + 25.0 * u, 13.0 * u, WHITE);
        slant(no.x, no.y, no.w, no.h, 10.0 * u, if no.contains(m) { hex(0xffffff, 0.2) } else { hex(0xffffff, 0.1) });
        text_c("やめる  [Esc]", no.x + no.w * 0.5, no.y + 25.0 * u, 13.0 * u, hex(0xffffff, 0.9));
        let click = is_mouse_button_pressed(MouseButton::Left);
        if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::N) || (click && no.contains(m)) {
            self.confirm = None;
        } else if is_key_pressed(KeyCode::Y) || (click && yes.contains(m)) {
            self.confirm = None;
            let Some(b) = song.bundle.clone() else { return None };
            return match crate::library::delete(&b) {
                Ok(()) => {
                    crate::library::set_message(format!("「{}」をごみ箱へ移しました", song.title));
                    Some(Go::ReloadEdit(idx.saturating_sub(1)))
                }
                Err(e) => {
                    self.note = (e, 4.0);
                    None
                }
            };
        }
        None
    }
}
