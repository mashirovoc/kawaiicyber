//! Discord 連携: いまの画面や遊んでいる曲を、Discord のアクティビティ (Rich Presence) に出す。
//! Discord のアプリが動いていれば自動でつながる。つながらなくても (Discord を起動していなくても) ゲームには影響しない。
//! 通信は別スレッドで行い、ゲームの描画を止めない。
//!
//! アプリ ID (Application ID) は、Discord Developer Portal で作ったアプリのもの。
//! 環境変数 KC_DISCORD_APP_ID か、%APPDATA%\kawaiicyber\discord.txt (1 行目に ID) か、下の DEFAULT_APP_ID。空なら何もしない。
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 開発者ポータルで作ったアプリの ID (公開してよい値)。空のときは設定ファイル・環境変数を見る
const DEFAULT_APP_ID: &str = "";
/// ポータルの Rich Presence アート素材につけた名前 (なければ画像なし)
const LARGE_IMAGE: &str = "kawaiicyber";

#[derive(Clone, PartialEq)]
pub struct Info {
    pub details: String,
    pub state: String,
    /// 経過時間の起点 (UNIX 秒)。None なら表示しない
    pub start: Option<i64>,
    /// 小さなアイコンの名前と説明 (任意)
    pub small: Option<(String, String)>,
}

static TX: OnceLock<Option<Sender<Option<Info>>>> = OnceLock::new();
static LAST: Mutex<Option<Option<Info>>> = Mutex::new(None);

pub fn app_id() -> String {
    if let Ok(v) = std::env::var("KC_DISCORD_APP_ID") {
        return v.trim().to_string();
    }
    if let Some(p) = std::env::var("APPDATA").ok().map(|a| std::path::PathBuf::from(a).join("kawaiicyber").join("discord.txt")) {
        if let Ok(t) = std::fs::read_to_string(p) {
            if let Some(l) = t.lines().next() {
                let l = l.trim();
                if !l.is_empty() {
                    return l.to_string();
                }
            }
        }
    }
    DEFAULT_APP_ID.to_string()
}

/// 現在の UNIX 秒
pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn sender() -> &'static Option<Sender<Option<Info>>> {
    TX.get_or_init(|| {
        let id = app_id();
        if id.is_empty() || std::env::var("KC_MUTE_DISCORD").is_ok() {
            return None;
        }
        let (tx, rx) = channel::<Option<Info>>();
        std::thread::spawn(move || worker(id, rx));
        Some(tx)
    })
}

/// アクティビティを更新する (同じ内容なら何もしない)。None なら消す
pub fn set(info: Option<Info>) {
    let Some(tx) = sender() else { return };
    let mut last = LAST.lock().unwrap();
    if last.as_ref() == Some(&info) {
        return;
    }
    *last = Some(info.clone());
    let _ = tx.send(info);
}

fn worker(id: String, rx: std::sync::mpsc::Receiver<Option<Info>>) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut cur: Option<Info> = None;
    let mut dirty = false;
    let mut last_try = Instant::now() - Duration::from_secs(60);
    loop {
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(i) => {
                cur = i;
                dirty = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(i) = rx.try_recv() {
            cur = i;
            dirty = true;
        }
        // Discord がまだ起動していないときは、15 秒おきにつなぎ直す
        if client.is_none() && last_try.elapsed() > Duration::from_secs(15) {
            last_try = Instant::now();
            let mut c = DiscordIpcClient::new(&id);
            let ok = c.connect();
            if std::env::var("KC_DISCORD_DEBUG").is_ok() {
                eprintln!("[discord] connect: {:?}", ok.as_ref().map(|_| "ok").map_err(|e| e.to_string()));
            }
            if ok.is_ok() {
                client = Some(c);
                dirty = true;
            }
        }
        if dirty {
            if let Some(c) = client.as_mut() {
                let r = match &cur {
                    Some(i) => {
                        let mut a = activity::Activity::new().details(i.details.as_str()).state(i.state.as_str());
                        if let Some(s) = i.start {
                            a = a.timestamps(activity::Timestamps::new().start(s));
                        }
                        let mut assets = activity::Assets::new().large_image(LARGE_IMAGE).large_text("KAWAII//CYBER");
                        if let Some((k, t)) = &i.small {
                            assets = assets.small_image(k.as_str()).small_text(t.as_str());
                        }
                        c.set_activity(a.assets(assets))
                    }
                    None => c.clear_activity(),
                };
                if std::env::var("KC_DISCORD_DEBUG").is_ok() {
                    eprintln!("[discord] set_activity: {:?}", r.as_ref().map(|_| "ok").map_err(|e| e.to_string()));
                }
                if r.is_err() {
                    client = None; // 切れたので、次の周期でつなぎ直す
                } else {
                    dirty = false;
                }
            }
        }
    }
}

/// 長い文字を Discord の上限 (128 文字) に収める
pub fn clip(s: &str) -> String {
    let mut o: String = s.chars().take(100).collect();
    if s.chars().count() > 100 {
        o.push('…');
    }
    o
}

