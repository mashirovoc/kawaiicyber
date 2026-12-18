//! osu! の譜面 (.osz) を .kawaiicy に変換する。取り込み (library.rs) から使う。
//! mania の譜面はそのままのキー数で、mania がなければ standard を 6 レーンに変換する。
use std::{collections::HashMap, fs, io::{Read, Write}, path::{Path, PathBuf}};

struct Hit {
    ms: f32,
    col: usize,
    end: Option<f32>,
}

struct Osu {
    audio: String,
    title: String,
    artist: String,
    creator: String,
    version: String,
    preview: f32,
    keys: usize,
    bg: Option<String>,
    timing: Vec<(f32, f32)>, // (開始 ms, 拍の長さ ms) 継承でないものだけ
    hits: Vec<Hit>,
}

fn parse_osu(text: &str, std: bool) -> Option<Osu> {
    let mut o = Osu { audio: String::new(), title: String::new(), artist: String::new(), creator: String::new(), version: String::new(), preview: -1.0, keys: 4, bg: None, timing: Vec::new(), hits: Vec::new() };
    let (mut mode, mut title_u, mut artist_u) = (0, String::new(), String::new());
    let (mut slider_mult, mut inherited): (f32, Vec<(f32, f32)>) = (1.4, Vec::new());
    let mut slider_tick = 1.0f32;
    let (mut std_busy, mut std_last, mut std_last_ms, mut std_dir, mut std_chord_ms) = ([0.0f32; 6], -1i32, -1e9f32, 1i32, -1e9f32);
    let mut sect = String::new();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            sect = line[1..line.len() - 1].to_string();
            continue;
        }
        match sect.as_str() {
            "General" | "Metadata" | "Difficulty" => {
                let Some((k, v)) = line.split_once(':') else { continue };
                let v = v.trim();
                match k.trim() {
                    "AudioFilename" => o.audio = v.to_string(),
                    "PreviewTime" => o.preview = v.parse().unwrap_or(-1.0),
                    "Mode" => mode = v.parse().unwrap_or(0),
                    "Title" => o.title = v.to_string(),
                    "TitleUnicode" => title_u = v.to_string(),
                    "Artist" => o.artist = v.to_string(),
                    "ArtistUnicode" => artist_u = v.to_string(),
                    "Creator" => o.creator = v.to_string(),
                    "Version" => o.version = v.to_string(),
                    "CircleSize" => o.keys = v.parse::<f32>().unwrap_or(4.0).round() as usize,
                    "SliderMultiplier" => slider_mult = v.parse().unwrap_or(1.4),
                    "SliderTickRate" => slider_tick = v.parse().unwrap_or(1.0),
                    _ => {}
                }
            }
            "Events" => {
                // 0,0,"bg.jpg",0,0
                let p: Vec<&str> = line.split(',').collect();
                if p.len() >= 3 && p[0].trim() == "0" && p[1].trim() == "0" && o.bg.is_none() {
                    o.bg = Some(p[2].trim().trim_matches('"').to_string());
                }
            }
            "TimingPoints" => {
                let p: Vec<&str> = line.split(',').collect();
                if p.len() >= 2 {
                    let (t, bl) = (p[0].trim().parse::<f32>().unwrap_or(0.0), p[1].trim().parse::<f32>().unwrap_or(0.0));
                    let uninherited = p.get(6).map(|s| s.trim() != "0").unwrap_or(true);
                    if uninherited && bl > 0.0 {
                        o.timing.push((t, bl));
                    } else if bl < 0.0 {
                        inherited.push((t, -100.0 / bl)); // スライダー速度の倍率
                    }
                }
            }
            "HitObjects" => {
                let p: Vec<&str> = line.split(',').collect();
                if p.len() < 5 {
                    continue;
                }
                let x: f32 = p[0].parse().unwrap_or(0.0);
                let ms: f32 = p[2].parse().unwrap_or(0.0);
                let ty: u32 = p[3].parse().unwrap_or(0);
                if std {
                    // osu!standard → 6 レーン (S D F J K L)。osu! の mania 変換に似せる:
                    // x 座標で列を決め、同じ列の連続を避け、速い並びは階段にする。finish / clap の音は 2 個同時押し。
                    // スライダーは、始点・途中のティック・折り返し・終点をノーツにする。スピナーは SPACE。
                    let sound: u32 = p[4].parse().unwrap_or(0);
                    let bl = o.timing.iter().rev().find(|t| t.0 <= ms + 1.0).or(o.timing.first()).map(|t| t.1).unwrap_or(500.0);
                    let base = ((x * 6.0 / 512.0).floor() as i32).clamp(0, 5);
                    // 使える列を選ぶ: 長押し中の列は避け、直前と同じ列の連打も避ける
                    let pick = |want: i32, ms: f32, busy: &[f32; 6], last: i32, last_ms: f32, dir: &mut i32| -> usize {
                        let gap = ms - last_ms;
                        let mut c = want;
                        if gap < 140.0 && last >= 0 {
                            // 速い並び: 階段 (端で折り返す)
                            c = last + *dir;
                            if !(0..=5).contains(&c) {
                                *dir = -*dir;
                                c = last + *dir;
                            }
                        } else if c == last && gap < 260.0 {
                            c = if c >= 3 { c - 1 } else { c + 1 };
                        }
                        for k in 0..6 {
                            for s in [1i32, -1] {
                                let cc = c + s * k;
                                if (0..=5).contains(&cc) && busy[cc as usize] <= ms + 1.0 {
                                    return cc as usize;
                                }
                            }
                        }
                        c.clamp(0, 5) as usize
                    };
                    if ty & 8 != 0 {
                        // スピナー: 始点と終点に SPACE
                        let end: f32 = p.get(5).and_then(|s| s.parse().ok()).unwrap_or(ms);
                        o.hits.push(Hit { ms, col: usize::MAX, end: None });
                        if end - ms > 800.0 {
                            o.hits.push(Hit { ms: end, col: usize::MAX, end: None });
                        }
                    } else if ty & 1 != 0 || ty & 2 != 0 {
                        let c = pick(base, ms, &std_busy, std_last, std_last_ms, &mut std_dir);
                        let mut end_ms = ms;
                        if ty & 2 != 0 {
                            let slides: f32 = p.get(6).and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.0).max(1.0);
                            let len: f32 = p.get(7).and_then(|s| s.parse().ok()).unwrap_or(0.0);
                            let sv = inherited.iter().rev().find(|t| t.0 <= ms + 1.0).map(|t| t.1).unwrap_or(1.0);
                            let one = len / (slider_mult * 100.0 * sv) * bl; // 1 往復の片道の時間
                            end_ms = ms + one * slides;
                            if slides <= 1.0 && one >= 180.0 {
                                // 1 方向の長いスライダー: 長押し + 途中のティックを別の列のタップに
                                o.hits.push(Hit { ms, col: c, end: Some(end_ms) });
                                let tp = bl / slider_tick.max(0.5);
                                let mut tk = ms + tp;
                                let mut alt = (c as i32 + 3) % 6;
                                while tk < end_ms - 60.0 {
                                    let tc = pick(alt, tk, &{ let mut b = std_busy; b[c] = end_ms; b }, -1, 0.0, &mut 1);
                                    o.hits.push(Hit { ms: tk, col: tc, end: None });
                                    alt = (tc as i32 + 1) % 6;
                                    tk += tp;
                                }
                            } else {
                                // 短いスライダーと折り返し: 始点・折り返し・終点をタップにする
                                o.hits.push(Hit { ms, col: c, end: None });
                                let mut cc = c as i32;
                                for k in 1..=(slides as i32) {
                                    let tk = ms + one * k as f32;
                                    cc = if k % 2 == 1 { (cc + 2).min(5) } else { (cc - 2).max(0) };
                                    let tc = pick(cc, tk, &std_busy, -1, 0.0, &mut 1);
                                    o.hits.push(Hit { ms: tk, col: tc, end: None });
                                }
                            }
                        } else {
                            o.hits.push(Hit { ms, col: c, end: None });
                        }
                        if ty & 2 != 0 && matches!(o.hits.last(), Some(h) if h.end.is_some()) {
                            std_busy[c] = end_ms;
                        }
                        // finish / clap は 2 個同時押し (近すぎる連続は避ける)
                        if sound & 12 != 0 && ms - std_chord_ms > 250.0 {
                            let c2 = pick(((c as i32) + 3) % 6, ms, &{ let mut b = std_busy; b[c] = ms + 1000.0; b }, -1, 0.0, &mut 1);
                            if c2 != c {
                                o.hits.push(Hit { ms, col: c2, end: None });
                                std_chord_ms = ms;
                            }
                        }
                        std_last = c as i32;
                        std_last_ms = end_ms.min(ms + 400.0);
                    }
                } else {
                    let col = ((x * o.keys as f32 / 512.0).floor() as usize).min(o.keys.saturating_sub(1));
                    let end = if ty & 128 != 0 { p.get(5).and_then(|s| s.split(':').next()).and_then(|s| s.parse::<f32>().ok()) } else { None };
                    if ty & 1 != 0 || ty & 128 != 0 {
                        o.hits.push(Hit { ms, col, end });
                    }
                }
            }
            _ => {}
        }
    }
    if (std && mode != 0) || (!std && mode != 3) || o.hits.is_empty() {
        return None;
    }
    if std {
        o.keys = 6;
    }
    if !title_u.is_empty() {
        o.title = title_u;
    }
    if !artist_u.is_empty() {
        o.artist = artist_u;
    }
    o.hits.sort_by(|a, b| a.ms.partial_cmp(&b.ms).unwrap());
    Some(o)
}

/// キー数ごとの、列 → レーンの割り当て
fn lane_map(keys: usize) -> Vec<&'static str> {
    match keys {
        1 => vec!["F"],
        2 => vec!["F", "J"],
        3 => vec!["F", "SPACE", "J"],
        4 => vec!["D", "F", "J", "K"],
        5 => vec!["D", "F", "SPACE", "J", "K"],
        6 => vec!["S", "D", "F", "J", "K", "L"],
        7 => vec!["S", "D", "F", "SPACE", "J", "K", "L"],
        8 => vec!["S", "D", "F", "F", "J", "J", "K", "L"],
        n => {
            let six = ["S", "D", "F", "J", "K", "L"];
            (0..n).map(|c| six[((c as f32 * 5.0 / (n - 1) as f32).round() as usize).min(5)]).collect()
        }
    }
}

fn clean(s: &str) -> String {
    let t: String = s.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    t.trim().trim_end_matches('.').to_string()
}

fn bucket(level: u32) -> usize {
    match level {
        0..=3 => 0,
        4..=6 => 1,
        7..=9 => 2,
        _ => 3,
    }
}

pub fn convert(src: &Path, force_keys: Option<usize>, out_dir: Option<&Path>) -> Result<(PathBuf, String), String> {
    // 中身を name -> bytes で集める (.osz は ZIP。フォルダならそのまま読む)
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    if src.is_dir() {
        for e in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
            if e.path().is_file() {
                files.insert(e.file_name().to_string_lossy().to_string(), fs::read(e.path()).map_err(|e| e.to_string())?);
            }
        }
    } else {
        let mut z = zip::ZipArchive::new(fs::File::open(src).map_err(|e| e.to_string())?).map_err(|e| format!("ZIP として読めません: {}", e))?;
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|e| e.to_string())?;
            if f.is_dir() {
                continue;
            }
            let mut b = Vec::new();
            f.read_to_end(&mut b).map_err(|e| e.to_string())?;
            let name = f.name().map(|n| n.replace('\\', "/")).unwrap_or_default();
            files.insert(name, b);
        }
    }
    let load = |std: bool| -> Vec<Osu> { files.iter().filter(|(n, _)| n.to_lowercase().ends_with(".osu")).filter_map(|(_, b)| parse_osu(&String::from_utf8_lossy(b), std)).collect() };
    let mut osus = load(false);
    if osus.is_empty() {
        // mania がなければ、osu!standard の譜面を 4 列に変換する
        osus = load(true);
        if osus.is_empty() {
            return Err("osu! の譜面 (mania / standard) が見つかりません".into());
        }
        println!("osu!mania の譜面がないので、osu!standard の譜面を 6 レーンに変換します (osu! の mania 変換に似せています)");
    }
    // キー数: 指定 > 最も多い (同数なら 4K)
    let keys = force_keys.unwrap_or_else(|| {
        let mut cnt: HashMap<usize, usize> = HashMap::new();
        for o in &osus {
            *cnt.entry(o.keys).or_default() += 1;
        }
        *cnt.iter().max_by_key(|(k, c)| (**c, **k == 4)).map(|(k, _)| k).unwrap_or(&4)
    });
    osus.retain(|o| o.keys == keys);
    if osus.is_empty() {
        return Err(format!("{}K の譜面がありません", keys));
    }
    let nps = |o: &Osu| o.hits.len() as f32 / ((o.hits.last().unwrap().ms - o.hits[0].ms) / 1000.0).max(1.0);
    osus.sort_by(|a, b| nps(a).partial_cmp(&nps(b)).unwrap());
    // 5 つ以上あるときは、均等に 4 つへ間引く
    if osus.len() > 4 {
        let n = osus.len();
        let pick: Vec<usize> = (0..4).map(|i| (i * (n - 1) + 1) / 3).collect();
        let mut k = 0;
        osus.retain(|_| {
            k += 1;
            pick.contains(&(k - 1))
        });
    }
    // 難易度名: 密度からのレベルで振り分け、重ならないようにする
    let levels: Vec<u32> = osus.iter().map(|o| (1.0 + nps(o) * 1.4).round().clamp(1.0, 14.0) as u32).collect();
    let mut idx: Vec<usize> = levels.iter().map(|l| bucket(*l)).collect();
    for i in (0..idx.len()).rev() {
        if i + 1 < idx.len() && idx[i] >= idx[i + 1] {
            idx[i] = idx[i + 1].saturating_sub(1);
        }
    }
    for i in 0..idx.len() {
        if i > 0 && idx[i] <= idx[i - 1] {
            idx[i] = idx[i - 1] + 1;
        }
    }
    let names = ["EASY", "NORMAL", "HYPER", "EXTRA"];
    let base = &osus[osus.len() - 1]; // 一番むずかしい譜面のメタ情報を使う
    let map = lane_map(keys);

    // タイミング: 最も長く続く BPM を代表にして、ビート列 (beats_ms) は全タイミングポイントから作る
    let mut tp = base.timing.clone();
    tp.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    if tp.is_empty() {
        tp.push((0.0, 500.0));
    }
    let last_ms = osus.iter().map(|o| o.hits.iter().map(|h| h.end.unwrap_or(h.ms)).fold(0.0f32, f32::max)).fold(0.0f32, f32::max);
    // 音声: ファイル名の大文字小文字は無視して探す
    let audio_name = files.keys().find(|k| k.eq_ignore_ascii_case(&base.audio) || k.to_lowercase() == base.audio.to_lowercase()).cloned().ok_or_else(|| format!("音声 {} が見つかりません", base.audio))?;
    let ext = audio_name.rsplit('.').next().unwrap_or("").to_lowercase();
    if !["mp3", "ogg", "wav", "flac"].contains(&ext.as_str()) {
        return Err(format!("対応していない音声形式です: {}", ext));
    }
    let mut length = last_ms / 1000.0 + 3.0;
    if let Ok(dec) = rodio::Decoder::new(std::io::Cursor::new(files[&audio_name].clone())) {
        use rodio::Source;
        let n = dec.channels().get() as usize * dec.sample_rate().get() as usize;
        if let Some(d) = dec.total_duration() {
            length = d.as_secs_f32();
        } else {
            length = dec.count() as f32 / n as f32;
        }
    }
    let mut beats: Vec<f32> = Vec::new();
    for (i, (t0, bl)) in tp.iter().enumerate() {
        let t1 = tp.get(i + 1).map(|x| x.0).unwrap_or(length * 1000.0);
        let mut t = *t0;
        while t < t1 - 1.0 {
            beats.push(t);
            t += bl;
        }
    }
    let main_bl = {
        let mut dur: HashMap<i32, f32> = HashMap::new();
        for (i, (t0, bl)) in tp.iter().enumerate() {
            let t1 = tp.get(i + 1).map(|x| x.0).unwrap_or(length * 1000.0);
            *dur.entry((bl * 100.0) as i32).or_default() += t1 - t0;
        }
        dur.into_iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|(k, _)| k as f32 / 100.0).unwrap_or(500.0)
    };
    let bpm = 60000.0 / main_bl;

    let cover = base.bg.as_ref().and_then(|b| files.keys().find(|k| k.to_lowercase() == b.to_lowercase()).cloned());
    let cover_name = cover.as_ref().map(|c| format!("cover.{}", c.rsplit('.').next().unwrap_or("jpg").to_lowercase()));

    let mut o = String::new();
    o.push_str("kawaiicy 1\n");
    o.push_str(&format!("title {}\nartist {}\naudio {}\n", base.title, base.artist, audio_name.rsplit('/').next().unwrap()));
    if let Some(c) = &cover_name {
        o.push_str(&format!("cover {}\n", c));
    }
    o.push_str(&format!("bpm {:.3}\noffset_ms {:.0}\nlength_s {:.1}\n", bpm, tp[0].0, length));
    if base.preview >= 0.0 {
        o.push_str(&format!("preview_ms {:.0}\n", base.preview));
    }
    o.push_str(&format!("charter {}\nbeats_ms", if base.creator.is_empty() { "osz2kawaiicy" } else { &base.creator }));
    for b in &beats {
        o.push_str(&format!(" {:.0}", b));
    }
    o.push_str("\n\n# 形式: <時刻ms> <レーン> [長押しの長さms]   レーン = S D F J K L SPACE\n");
    for (i, os) in osus.iter().enumerate() {
        o.push_str(&format!("[{}]\nlevel {}\n", names[idx[i]], levels[i]));
        let mut seen = std::collections::HashSet::new();
        for h in &os.hits {
            let lane = if h.col == usize::MAX { "SPACE" } else { map[h.col.min(map.len() - 1)] };
            if !seen.insert(((h.ms * 10.0) as i64, lane)) {
                continue; // 8K 以上でまとめた列が同時になったとき
            }
            match h.end {
                Some(e) if lane != "SPACE" && e - h.ms >= 80.0 => o.push_str(&format!("{:.0} {} {:.0}\n", h.ms, lane, e - h.ms)),
                _ => o.push_str(&format!("{:.0} {}\n", h.ms, lane)),
            }
        }
        o.push('\n');
    }

    let stem = clean(&format!("{}", base.title));
    let stem = if stem.is_empty() { "song".to_string() } else { stem };
    let dir = out_dir.map(|d| d.to_path_buf()).unwrap_or_else(|| src.parent().map(|p| p.to_path_buf()).unwrap_or_default());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{}.kawaiicy", stem));
    let mut zw = zip::ZipWriter::new(fs::File::create(&out).map_err(|e| e.to_string())?);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let w = |zw: &mut zip::ZipWriter<fs::File>, n: &str, b: &[u8]| -> Result<(), String> {
        zw.start_file(n, opt).map_err(|e| e.to_string())?;
        zw.write_all(b).map_err(|e| e.to_string())
    };
    w(&mut zw, "chart.txt", o.as_bytes())?;
    w(&mut zw, audio_name.rsplit('/').next().unwrap(), &files[&audio_name])?;
    if let (Some(c), Some(n)) = (&cover, &cover_name) {
        w(&mut zw, n, &files[c])?;
    }
    zw.finish().map_err(|e| e.to_string())?;
    let summary = format!("{}  {}K  {}", base.title, keys, osus.iter().enumerate().map(|(i, os)| format!("{} {}ノーツ Lv{}", names[idx[i]], os.hits.len(), levels[i])).collect::<Vec<_>>().join(" / "));
    Ok((out, summary))
}

