//! Discord Social SDK (ゲーム内チャット・ボイスチャット)。
//! SDK の C API (discord_partner_sdk.dll) を、実行時に読み込んで呼ぶ。DLL が無ければ、機能がないだけでゲームは普通に動く。
//!
//! 流れ: ログイン (OAuth2 + PKCE: ブラウザか Discord アプリで許可) → 接続 → 全員が入る共通ロビー "kawaiicyber-global" に参加
//!       → ロビーのチャット / ロビーのボイスチャット (通話)。
//! コールバックは Discord_RunCallbacks() の中で呼ばれるので、イベントを溜めて、毎フレーム update() で処理する。
use libloading::Library;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

/// 開発者ポータルのアプリ ID (discord.rs と同じもの)
fn app_id() -> u64 {
    crate::discord::app_id().parse().unwrap_or(0)
}

/// ゲーム内のテキストチャンネル (Discord サーバーの同名チャンネルに対応)
pub const CHANNELS: [&str; 4] = ["general", "english", "日本語", "한국어"];
const CHAN_KEYS: [&str; 4] = ["general", "english", "ja", "ko"];
pub const N_CHAN: usize = CHANNELS.len();
/// ボイスの部屋の数 (Room1〜4)
pub const VC_ROOMS: usize = 4;

// ---------------------------------------------------------------- C の型
#[repr(C)]
#[derive(Clone, Copy)]
struct DStr {
    ptr: *mut u8,
    size: usize,
}
#[repr(C)]
struct H1 {
    p: *mut c_void,
}
#[repr(C)]
struct H3 {
    p: [*mut c_void; 3],
}
#[repr(C)]
struct U64Span {
    ptr: *mut u64,
    size: usize,
}

fn zero1() -> H1 {
    H1 { p: std::ptr::null_mut() }
}
fn zero3() -> H3 {
    H3 { p: [std::ptr::null_mut(); 3] }
}
fn ds(s: &str) -> DStr {
    DStr { ptr: s.as_ptr() as *mut u8, size: s.len() }
}
fn empty_ds() -> DStr {
    DStr { ptr: std::ptr::null_mut(), size: 0 }
}
/// C の文字列をコピーして取る (所有権は移さない)
fn to_string(d: DStr) -> String {
    if d.ptr.is_null() || d.size == 0 {
        return String::new();
    }
    unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(d.ptr, d.size)).to_string() }
}

type P = *const c_void;
type Ud = *mut c_void;

// ---------------------------------------------------------------- 関数の読み込み
macro_rules! api {
    ($($name:ident ( $($an:ident : $at:ty),* ) $(-> $rt:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api {
            _lib: Library,
            $($name: unsafe extern "C" fn($($at),*) $(-> $rt)?,)*
        }
        impl Api {
            fn load() -> Result<Api, String> {
                unsafe {
                    let lib = Library::new("discord_partner_sdk.dll").map_err(|e| format!("discord_partner_sdk.dll を読めません: {e}"))?;
                    Ok(Api {
                        $($name: *lib.get::<unsafe extern "C" fn($($at),*) $(-> $rt)?>(concat!("Discord_", stringify!($name), "\0").as_bytes()).map_err(|e| format!("{}: {e}", stringify!($name)))?,)*
                        _lib: lib,
                    })
                }
            }
        }
    };
}

api! {
    RunCallbacks();
    Free(p: *mut c_void);
    Client_Init(c: *mut H1);
    Client_SetApplicationId(c: *mut H1, id: u64);
    Client_AddLogCallback(c: *mut H1, cb: P, free: P, ud: Ud, sev: i32);
    Client_SetStatusChangedCallback(c: *mut H1, cb: P, free: P, ud: Ud);
    Client_SetMessageCreatedCallback(c: *mut H1, cb: P, free: P, ud: Ud);
    Client_Connect(c: *mut H1);
    Client_Disconnect(c: *mut H1);
    Client_UpdateToken(c: *mut H1, ty: i32, token: DStr, cb: P, free: P, ud: Ud);
    Client_GetDefaultCommunicationScopes(rv: *mut DStr);
    Client_CreateAuthorizationCodeVerifier(c: *mut H1, rv: *mut H1);
    Client_Authorize(c: *mut H1, args: *mut H1, cb: P, free: P, ud: Ud);
    Client_GetToken(c: *mut H1, app: u64, code: DStr, verifier: DStr, redirect: DStr, cb: P, free: P, ud: Ud);
    Client_RefreshToken(c: *mut H1, app: u64, refresh: DStr, cb: P, free: P, ud: Ud);
    Client_CreateOrJoinLobby(c: *mut H1, secret: DStr, cb: P, free: P, ud: Ud);
    Client_SendLobbyMessage(c: *mut H1, lobby: u64, content: DStr, cb: P, free: P, ud: Ud);
    Client_GetMessageHandle(c: *mut H1, id: u64, rv: *mut H1) -> bool;
    Client_GetUser(c: *mut H1, id: u64, rv: *mut H1) -> bool;
    Client_GetCurrentUser(c: *mut H1, rv: *mut H1);
    Client_StartCall(c: *mut H1, channel: u64, rv: *mut H3) -> bool;
    Client_EndCall(c: *mut H1, channel: u64, cb: P, free: P, ud: Ud);
    Client_SetSelfMuteAll(c: *mut H1, mute: bool);
    Client_SetSelfDeafAll(c: *mut H1, deaf: bool);
    AuthorizationArgs_Init(a: *mut H1);
    AuthorizationArgs_Drop(a: *mut H1);
    AuthorizationArgs_SetClientId(a: *mut H1, id: u64);
    AuthorizationArgs_SetScopes(a: *mut H1, s: DStr);
    AuthorizationArgs_SetCodeChallenge(a: *mut H1, ch: *mut H1);
    AuthorizationCodeVerifier_Challenge(v: *mut H1, rv: *mut H1);
    AuthorizationCodeVerifier_Verifier(v: *mut H1, rv: *mut DStr);
    AuthorizationCodeVerifier_Drop(v: *mut H1);
    AuthorizationCodeChallenge_Drop(c: *mut H1);
    ClientResult_Successful(r: *mut H1) -> bool;
    ClientResult_Error(r: *mut H1, rv: *mut DStr);
    UserHandle_Id(u: *mut H1) -> u64;
    UserHandle_DisplayName(u: *mut H1, rv: *mut DStr);
    UserHandle_AvatarUrl(u: *mut H1, animated: i32, stat: i32, rv: *mut DStr);
    UserHandle_Drop(u: *mut H1);
    MessageHandle_Content(m: *mut H1, rv: *mut DStr);
    MessageHandle_AuthorId(m: *mut H1) -> u64;
    MessageHandle_ChannelId(m: *mut H1) -> u64;
    MessageHandle_Drop(m: *mut H1);
    Call_SetStatusChangedCallback(c: *mut H3, cb: P, free: P, ud: Ud);
    Call_SetParticipantChangedCallback(c: *mut H3, cb: P, free: P, ud: Ud);
    Call_SetSpeakingStatusChangedCallback(c: *mut H3, cb: P, free: P, ud: Ud);
    Call_SetOnVoiceStateChangedCallback(c: *mut H3, cb: P, free: P, ud: Ud);
    Call_GetVoiceStateHandle(c: *mut H3, id: u64, rv: *mut H1) -> bool;
    VoiceStateHandle_SelfMute(h: *mut H1) -> bool;
    VoiceStateHandle_SelfDeaf(h: *mut H1) -> bool;
    VoiceStateHandle_Drop(h: *mut H1);
    Call_GetParticipants(c: *mut H3, rv: *mut U64Span);
    Call_Drop(c: *mut H3);
}

static API: OnceLock<Api> = OnceLock::new();
fn api() -> &'static Api {
    API.get().expect("api loaded")
}
// Api は生ポインタを含まない (関数ポインタと Library だけ) ので、スレッド間で共有してよい
unsafe impl Sync for Api {}
unsafe impl Send for Api {}

// ---------------------------------------------------------------- コールバックからのイベント
enum Event {
    Status(i32, i32, i32),
    Auth { ok: bool, code: String, redirect: String, err: String },
    Token { ok: bool, access: String, refresh: String, expires: i32, err: String },
    Updated(bool),
    /// idx: 0..4 = テキストチャンネル、100 + n = ボイスの部屋 n
    Lobby { ok: bool, id: u64, err: String, idx: usize },
    Message(u64),
    CallStatus(i32, i32),
    Participant(u64, bool),
    Speaking(u64, bool),
    VoiceState(u64),
    Log(String),
}

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
fn push(e: Event) {
    EVENTS.lock().unwrap().push(e);
}
fn result_err(r: *mut H1) -> (bool, String) {
    unsafe {
        let ok = (api().ClientResult_Successful)(r);
        let mut e = empty_ds();
        if !ok {
            (api().ClientResult_Error)(r, &mut e);
        }
        let s = to_string(e);
        if !e.ptr.is_null() {
            (api().Free)(e.ptr as *mut c_void);
        }
        (ok, s)
    }
}

extern "C" fn cb_log(msg: DStr, sev: i32, _ud: Ud) {
    if sev >= 3 || std::env::var("KC_DISCORD_DEBUG").is_ok() {
        push(Event::Log(to_string(msg)));
    }
}
extern "C" fn cb_status(status: i32, err: i32, detail: i32, _ud: Ud) {
    push(Event::Status(status, err, detail));
}
extern "C" fn cb_auth(r: *mut H1, code: DStr, redirect: DStr, _ud: Ud) {
    let (ok, err) = result_err(r);
    push(Event::Auth { ok, code: to_string(code), redirect: to_string(redirect), err });
}
extern "C" fn cb_token(r: *mut H1, access: DStr, refresh: DStr, _ty: i32, expires: i32, _scopes: DStr, _ud: Ud) {
    let (ok, err) = result_err(r);
    push(Event::Token { ok, access: to_string(access), refresh: to_string(refresh), expires, err });
}
extern "C" fn cb_updated(r: *mut H1, _ud: Ud) {
    let (ok, err) = result_err(r);
    if !ok {
        push(Event::Log(format!("UpdateToken: {}", err)));
    }
    push(Event::Updated(ok));
}
extern "C" fn cb_lobby(r: *mut H1, id: u64, ud: Ud) {
    let (ok, err) = result_err(r);
    push(Event::Lobby { ok, id, err, idx: ud as usize });
}
extern "C" fn cb_sent(r: *mut H1, _id: u64, _ud: Ud) {
    let (ok, err) = result_err(r);
    if !ok {
        push(Event::Log(format!("送信できませんでした: {}", err)));
    }
}
extern "C" fn cb_msg(id: u64, _ud: Ud) {
    push(Event::Message(id));
}
extern "C" fn cb_call_status(status: i32, err: i32, _detail: i32, _ud: Ud) {
    push(Event::CallStatus(status, err));
}
extern "C" fn cb_participant(id: u64, added: bool, _ud: Ud) {
    push(Event::Participant(id, added));
}
extern "C" fn cb_voice_state(id: u64, _ud: Ud) {
    push(Event::VoiceState(id));
}
extern "C" fn cb_speaking(id: u64, on: bool, _ud: Ud) {
    push(Event::Speaking(id, on));
}
extern "C" fn cb_end_call(_ud: Ud) {}

// ---------------------------------------------------------------- 公開する状態
#[derive(Clone, PartialEq)]
pub enum Phase {
    /// SDK が使えない (DLL がない・アプリ ID がない)
    Unavailable(String),
    LoggedOut,
    /// ブラウザ / Discord アプリでの許可を待っている
    LoggingIn,
    Connecting,
    Ready,
}

#[derive(Clone)]
pub struct ChatMsg {
    /// チャンネルの番号 (CHANNELS の添字)
    pub chan: usize,
    pub author: String,
    pub author_id: u64,
    pub text: String,
    pub mine: bool,
    /// 受け取った時刻 (時, 分)
    pub at: (u32, u32),
}

#[derive(Clone)]
pub struct Member {
    pub id: u64,
    pub name: String,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
}

pub struct Social {
    client: Box<H1>,
    pub phase: Phase,
    /// 画面に出す短い知らせ (エラーなど)
    pub note: String,
    pub me: Option<String>,
    me_id: u64,
    pub msgs: Vec<ChatMsg>,
    chan: [u64; N_CHAN],
    vc: [u64; VC_ROOMS],
    /// ロビーに入れたらすぐ通話を始める部屋
    pending_vc: Option<usize>,
    /// いま通話している部屋
    pub cur_vc: Option<usize>,
    /// ロビーへの参加の待ち行列 (0..4 = テキストチャンネル、100 + n = ボイスの部屋)。Discord のリクエスト制限を避けて、間をあけて 1 つずつ出す
    join_q: std::collections::VecDeque<usize>,
    next_join: std::time::Instant,
    verifier: Option<String>,
    // ボイス
    call: Option<Box<H3>>,
    pub in_call: bool,
    pub call_status: i32,
    pub muted: bool,
    pub deafened: bool,
    pub members: Vec<Member>,
    names: std::collections::HashMap<u64, String>,
    /// アイコン (id → 64x64 の RGBA)。None は取得中 / 失敗
    avatars: std::collections::HashMap<u64, Option<(u32, u32, Vec<u8>)>>,
}

fn token_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var("APPDATA").ok()?).join("kawaiicyber").join("discord_token.txt"))
}

fn unix_now() -> i64 {
    crate::discord::unix_now()
}

impl Social {
    /// SDK を読み込んで初期化する。使えないときは Phase::Unavailable になる
    pub fn new() -> Social {
        let mut s = Social {
            client: Box::new(zero1()),
            phase: Phase::LoggedOut,
            note: String::new(),
            me: None,
            me_id: 0,
            msgs: Vec::new(),
            chan: [0; N_CHAN],
            vc: [0; VC_ROOMS],
            pending_vc: None,
            cur_vc: None,
            join_q: std::collections::VecDeque::new(),
            next_join: std::time::Instant::now(),
            verifier: None,
            call: None,
            in_call: false,
            call_status: 0,
            muted: false,
            deafened: false,
            members: Vec::new(),
            names: std::collections::HashMap::new(),
            avatars: std::collections::HashMap::new(),
        };
        let id = app_id();
        if id == 0 {
            s.phase = Phase::Unavailable("Discord のアプリ ID が設定されていません".into());
            return s;
        }
        if API.get().is_none() {
            match Api::load() {
                Ok(a) => {
                    let _ = API.set(a);
                }
                Err(e) => {
                    s.phase = Phase::Unavailable(e);
                    return s;
                }
            }
        }
        unsafe {
            let a = api();
            (a.Client_Init)(&mut *s.client);
            (a.Client_SetApplicationId)(&mut *s.client, id);
            (a.Client_AddLogCallback)(&mut *s.client, cb_log as P, std::ptr::null(), std::ptr::null_mut(), 3);
            (a.Client_SetStatusChangedCallback)(&mut *s.client, cb_status as P, std::ptr::null(), std::ptr::null_mut());
            (a.Client_SetMessageCreatedCallback)(&mut *s.client, cb_msg as P, std::ptr::null(), std::ptr::null_mut());
        }
        s.try_saved_token();
        s
    }

    /// 前回のログインの記録があれば、そのまま接続する
    fn try_saved_token(&mut self) {
        let Some(p) = token_path() else { return };
        let Ok(t) = std::fs::read_to_string(p) else { return };
        let mut l = t.lines();
        let (Some(access), Some(refresh), Some(exp)) = (l.next(), l.next(), l.next().and_then(|e| e.trim().parse::<i64>().ok())) else { return };
        if exp > unix_now() + 120 && !access.is_empty() {
            self.use_token(access);
        } else if !refresh.is_empty() {
            self.phase = Phase::Connecting;
            unsafe { (api().Client_RefreshToken)(&mut *self.client, app_id(), ds(refresh), cb_token as P, std::ptr::null(), std::ptr::null_mut()) };
        }
    }

    fn use_token(&mut self, access: &str) {
        self.phase = Phase::Connecting;
        unsafe { (api().Client_UpdateToken)(&mut *self.client, 1, ds(access), cb_updated as P, std::ptr::null(), std::ptr::null_mut()) };
    }

    /// ログインを始める (ブラウザか Discord アプリが開いて、許可を求められる)
    pub fn login(&mut self) {
        if self.phase != Phase::LoggedOut {
            return;
        }
        self.note.clear();
        unsafe {
            let a = api();
            let c = &mut *self.client as *mut H1;
            let mut verifier = zero1();
            (a.Client_CreateAuthorizationCodeVerifier)(c, &mut verifier);
            let mut challenge = zero1();
            (a.AuthorizationCodeVerifier_Challenge)(&mut verifier, &mut challenge);
            let mut v = empty_ds();
            (a.AuthorizationCodeVerifier_Verifier)(&mut verifier, &mut v);
            self.verifier = Some(to_string(v));
            if !v.ptr.is_null() {
                (a.Free)(v.ptr as *mut c_void);
            }
            let mut args = zero1();
            (a.AuthorizationArgs_Init)(&mut args);
            (a.AuthorizationArgs_SetClientId)(&mut args, app_id());
            let mut scopes = empty_ds();
            (a.Client_GetDefaultCommunicationScopes)(&mut scopes);
            (a.AuthorizationArgs_SetScopes)(&mut args, scopes);
            (a.AuthorizationArgs_SetCodeChallenge)(&mut args, &mut challenge);
            (a.Client_Authorize)(c, &mut args, cb_auth as P, std::ptr::null(), std::ptr::null_mut());
            if !scopes.ptr.is_null() {
                (a.Free)(scopes.ptr as *mut c_void);
            }
            (a.AuthorizationArgs_Drop)(&mut args);
            (a.AuthorizationCodeChallenge_Drop)(&mut challenge);
            (a.AuthorizationCodeVerifier_Drop)(&mut verifier);
        }
        self.phase = Phase::LoggingIn;
    }

    /// ログアウトして、保存したログイン情報を消す
    pub fn logout(&mut self) {
        self.leave_voice();
        if let Phase::Ready | Phase::Connecting = self.phase {
            unsafe { (api().Client_Disconnect)(&mut *self.client) };
        }
        if let Some(p) = token_path() {
            let _ = std::fs::remove_file(p);
        }
        self.phase = Phase::LoggedOut;
        self.me = None;
        self.chan = [0; N_CHAN];
        self.vc = [0; VC_ROOMS];
        self.msgs.clear();
    }

    pub fn send(&mut self, chan: usize, text: &str) {
        let t = text.trim();
        let lobby = self.chan.get(chan).copied().unwrap_or(0);
        if t.is_empty() || lobby == 0 || self.phase != Phase::Ready {
            return;
        }
        unsafe { (api().Client_SendLobbyMessage)(&mut *self.client, lobby, ds(t), cb_sent as P, std::ptr::null(), std::ptr::null_mut()) };
    }

    /// チャットに参加済みか (ロビーに入れたか)
    pub fn lobby_ready(&self) -> bool {
        self.phase == Phase::Ready && self.chan[0] != 0
    }

    /// ボイスの部屋 room (0..15) に入る。別の部屋にいれば、先に抜ける
    pub fn join_voice(&mut self, room: usize) {
        if self.phase != Phase::Ready || room >= VC_ROOMS {
            return;
        }
        if self.cur_vc == Some(room) {
            return;
        }
        if self.in_call {
            self.leave_voice();
        }
        if self.vc[room] == 0 {
            // 部屋のロビーに入ってから通話を始める (待ち行列の先頭に入れる)
            self.pending_vc = Some(room);
            self.join_q.retain(|i| *i != 100 + room);
            self.join_q.push_front(100 + room);
            return;
        }
        self.start_call(room);
    }

    fn start_call(&mut self, room: usize) {
        unsafe {
            let a = api();
            let mut call = Box::new(zero3());
            if (a.Client_StartCall)(&mut *self.client, self.vc[room], &mut *call) {
                (a.Call_SetStatusChangedCallback)(&mut *call, cb_call_status as P, std::ptr::null(), std::ptr::null_mut());
                (a.Call_SetParticipantChangedCallback)(&mut *call, cb_participant as P, std::ptr::null(), std::ptr::null_mut());
                (a.Call_SetSpeakingStatusChangedCallback)(&mut *call, cb_speaking as P, std::ptr::null(), std::ptr::null_mut());
                (a.Call_SetOnVoiceStateChangedCallback)(&mut *call, cb_voice_state as P, std::ptr::null(), std::ptr::null_mut());
                self.call = Some(call);
                self.cur_vc = Some(room);
                self.in_call = true;
                self.members.clear();
                self.refresh_members();
            } else {
                self.note = "ボイスチャットを始められませんでした".into();
            }
        }
    }

    pub fn leave_voice(&mut self) {
        if !self.in_call {
            return;
        }
        let room = self.cur_vc.take();
        unsafe {
            let a = api();
            (a.Client_EndCall)(&mut *self.client, room.map(|r| self.vc[r]).unwrap_or(0), cb_end_call as P, std::ptr::null(), std::ptr::null_mut());
            if let Some(mut c) = self.call.take() {
                (a.Call_Drop)(&mut *c);
            }
        }
        self.in_call = false;
        self.members.clear();
        self.call_status = 0;
    }

    pub fn set_mute(&mut self, m: bool) {
        self.muted = m;
        unsafe { (api().Client_SetSelfMuteAll)(&mut *self.client, m) };
    }

    pub fn set_deaf(&mut self, d: bool) {
        self.deafened = d;
        unsafe { (api().Client_SetSelfDeafAll)(&mut *self.client, d) };
    }

    fn user_name(&mut self, id: u64) -> String {
        if let Some(n) = self.names.get(&id) {
            return n.clone();
        }
        let mut name = format!("user{}", id % 10000);
        unsafe {
            let a = api();
            let mut u = zero1();
            if (a.Client_GetUser)(&mut *self.client, id, &mut u) {
                let mut d = empty_ds();
                (a.UserHandle_DisplayName)(&mut u, &mut d);
                let s = to_string(d);
                if !d.ptr.is_null() {
                    (a.Free)(d.ptr as *mut c_void);
                }
                if !s.is_empty() {
                    name = s;
                }
                (a.UserHandle_Drop)(&mut u);
                self.names.insert(id, name.clone());
            }
        }
        name
    }

    fn refresh_members(&mut self) {
        let Some(call) = self.call.as_mut() else { return };
        let mut ids: Vec<u64> = Vec::new();
        unsafe {
            let a = api();
            let mut span = U64Span { ptr: std::ptr::null_mut(), size: 0 };
            (a.Call_GetParticipants)(&mut **call, &mut span);
            if !span.ptr.is_null() {
                ids = std::slice::from_raw_parts(span.ptr, span.size).to_vec();
                (a.Free)(span.ptr as *mut c_void);
            }
        }
        let old = std::mem::take(&mut self.members);
        for id in ids {
            let speaking = old.iter().find(|m| m.id == id).map(|m| m.speaking).unwrap_or(false);
            let name = self.user_name(id);
            let (muted, deafened) = self.voice_state(id);
            self.members.push(Member { id, name, speaking, muted, deafened });
        }
    }

    /// 毎フレーム呼ぶ: SDK のコールバックを回して、溜まったイベントを処理する
    pub fn update(&mut self) {
        if matches!(self.phase, Phase::Unavailable(_)) {
            return;
        }
        let before = self.phase.clone();
        self.update_inner();
        if self.phase != before && std::env::var("KC_DISCORD_DEBUG").is_ok() {
            eprintln!("[social] phase -> {}", match &self.phase { Phase::LoggedOut => "LoggedOut", Phase::LoggingIn => "LoggingIn", Phase::Connecting => "Connecting", Phase::Ready => "Ready", Phase::Unavailable(_) => "Unavailable" });
        }
    }

    fn update_inner(&mut self) {
        // ロビーへの参加は、2 秒おきに 1 つずつ
        if self.phase == Phase::Ready && std::time::Instant::now() >= self.next_join {
            while let Some(idx) = self.join_q.pop_front() {
                let already = if idx >= 100 { self.vc.get(idx - 100).copied().unwrap_or(0) != 0 } else { self.chan.get(idx).copied().unwrap_or(0) != 0 };
                if already {
                    continue;
                }
                self.create_or_join(idx);
                self.next_join = std::time::Instant::now() + std::time::Duration::from_millis(2200);
                break;
            }
        }
        unsafe { (api().RunCallbacks)() };
        self.collect_avatars();
        let events: Vec<Event> = std::mem::take(&mut *EVENTS.lock().unwrap());
        for e in events {
            match e {
                Event::Log(l) => {
                    if std::env::var("KC_DISCORD_DEBUG").is_ok() {
                        eprintln!("[social] {}", l);
                    }
                }
                Event::Auth { ok, code, redirect, err } => {
                    if ok {
                        let v = self.verifier.clone().unwrap_or_default();
                        unsafe { (api().Client_GetToken)(&mut *self.client, app_id(), ds(&code), ds(&v), ds(&redirect), cb_token as P, std::ptr::null(), std::ptr::null_mut()) };
                    } else {
                        self.phase = Phase::LoggedOut;
                        self.note = format!("ログインできませんでした: {}", err);
                    }
                }
                Event::Token { ok, access, refresh, expires, err } => {
                    if ok {
                        if let Some(p) = token_path() {
                            if let Some(d) = p.parent() {
                                let _ = std::fs::create_dir_all(d);
                            }
                            let _ = std::fs::write(p, format!("{}\n{}\n{}\n", access, refresh, unix_now() + expires as i64));
                        }
                        self.use_token(&access);
                    } else {
                        self.phase = Phase::LoggedOut;
                        self.note = format!("ログインできませんでした: {}", err);
                        if let Some(p) = token_path() {
                            let _ = std::fs::remove_file(p);
                        }
                    }
                }
                Event::Updated(ok) => {
                    if ok {
                        unsafe { (api().Client_Connect)(&mut *self.client) };
                    } else {
                        self.phase = Phase::LoggedOut;
                        self.note = "ログインの有効期限が切れました。もう一度ログインしてください".into();
                    }
                }
                Event::Status(status, err, _detail) => match status {
                    3 => {
                        self.phase = Phase::Ready;
                        unsafe {
                            let a = api();
                            let mut u = zero1();
                            (a.Client_GetCurrentUser)(&mut *self.client, &mut u);
                            self.me_id = (a.UserHandle_Id)(&mut u);
                            let mut d = empty_ds();
                            (a.UserHandle_DisplayName)(&mut u, &mut d);
                            self.me = Some(to_string(d));
                            if !d.ptr.is_null() {
                                (a.Free)(d.ptr as *mut c_void);
                            }
                            (a.UserHandle_Drop)(&mut u);
                            // 順番に (リクエスト制限を避けて間をあける)
                            self.join_q.clear();
                            self.join_q.extend(0..N_CHAN);
                            self.next_join = std::time::Instant::now();
                        }
                    }
                    0 => {
                        if self.phase == Phase::Ready || self.phase == Phase::Connecting {
                            self.phase = Phase::LoggedOut;
                            if err != 0 {
                                self.note = "Discord との接続が切れました".into();
                            }
                        }
                    }
                    1 | 2 | 4 | 6 => {
                        if self.phase != Phase::Ready {
                            self.phase = Phase::Connecting;
                        }
                    }
                    _ => {}
                },
                Event::Lobby { ok, id, err, idx } => {
                    if std::env::var("KC_DISCORD_DEBUG").is_ok() {
                        eprintln!("[social] lobby: ok={} id={} err={}", ok, id, err);
                    }
                    if ok {
                        if idx >= 100 {
                            let room = idx - 100;
                            if room < VC_ROOMS {
                                self.vc[room] = id;
                                if self.pending_vc == Some(room) {
                                    self.pending_vc = None;
                                    self.start_call(room);
                                }
                            }
                        } else if idx < N_CHAN {
                            self.chan[idx] = id;
                        }
                    } else if err.contains("制限") || err.to_lowercase().contains("rate") {
                        // リクエスト制限: しばらく待って、もう一度
                        self.join_q.push_front(idx);
                        self.next_join = std::time::Instant::now() + std::time::Duration::from_secs(10);
                    } else {
                        self.note = format!("参加できませんでした: {}", err);
                        if idx >= 100 && self.pending_vc == Some(idx - 100) {
                            self.pending_vc = None;
                        }
                    }
                }
                Event::Message(id) => unsafe {
                    if std::env::var("KC_DISCORD_DEBUG").is_ok() {
                        eprintln!("[social] message {}", id);
                    }
                    let a = api();
                    let mut m = zero1();
                    if (a.Client_GetMessageHandle)(&mut *self.client, id, &mut m) {
                        let channel = (a.MessageHandle_ChannelId)(&mut m);
                        if let Some(chan) = self.chan.iter().position(|c| *c == channel && channel != 0) {
                            let author = (a.MessageHandle_AuthorId)(&mut m);
                            let mut d = empty_ds();
                            (a.MessageHandle_Content)(&mut m, &mut d);
                            let text = to_string(d);
                            if !d.ptr.is_null() {
                                (a.Free)(d.ptr as *mut c_void);
                            }
                            let name = self.user_name(author);
                            let (h, mi, _) = crate::gfx::local_time();
                            self.msgs.push(ChatMsg { chan, author: name, author_id: author, text, mine: author == self.me_id, at: (h, mi) });
                            if self.msgs.len() > 300 {
                                self.msgs.remove(0);
                            }
                        }
                        (a.MessageHandle_Drop)(&mut m);
                    }
                },
                Event::CallStatus(status, _err) => {
                    if std::env::var("KC_DISCORD_DEBUG").is_ok() {
                        eprintln!("[social] call status {}", status);
                    }
                    self.call_status = status;
                    if status == 0 && self.in_call {
                        // 切断された
                        if let Some(mut c) = self.call.take() {
                            unsafe { (api().Call_Drop)(&mut *c) };
                        }
                        self.in_call = false;
                        self.members.clear();
                    }
                }
                Event::Participant(_id, _added) => self.refresh_members(),
                Event::VoiceState(id) => {
                    let (muted, deafened) = self.voice_state(id);
                    if let Some(m) = self.members.iter_mut().find(|m| m.id == id) {
                        m.muted = muted;
                        m.deafened = deafened;
                    }
                }
                Event::Speaking(id, on) => {
                    if let Some(m) = self.members.iter_mut().find(|m| m.id == id) {
                        m.speaking = on;
                    }
                }
            }
        }
    }
}

/// 開発用: SDK が読み込めて、クライアントを作れるか (KC_SOCIAL_TEST=1)
pub fn selftest() {
    let mut s = Social::new();
    match &s.phase {
        Phase::Unavailable(e) => println!("social: unavailable: {}", e),
        p => println!("social: init ok, phase = {}", match p { Phase::LoggedOut => "LoggedOut", Phase::LoggingIn => "LoggingIn", Phase::Connecting => "Connecting", Phase::Ready => "Ready", _ => "?" }),
    }
    for _ in 0..30 {
        s.update();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("social: after 1.5s phase = {}", match &s.phase { Phase::LoggedOut => "LoggedOut", Phase::LoggingIn => "LoggingIn", Phase::Connecting => "Connecting", Phase::Ready => "Ready", Phase::Unavailable(_) => "Unavailable" });
}

// ---------------------------------------------------------------- ユーザーのアイコン
/// 取得できたアイコン (id, RGBA)。取得は別スレッドで行い、update() で取り込む
static AVATAR_DONE: Mutex<Vec<(u64, Option<(u32, u32, Vec<u8>)>)>> = Mutex::new(Vec::new());

fn fetch_avatar(id: u64, url: String) {
    std::thread::spawn(move || {
        let res = (|| -> Option<(u32, u32, Vec<u8>)> {
            let u = if url.contains('?') { format!("{}&size=64", url) } else { format!("{}?size=64", url) };
            let resp = ureq::get(&u).timeout(std::time::Duration::from_secs(8)).call().ok()?;
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(resp.into_reader(), 3_000_000), &mut bytes).ok()?;
            let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
            let img = image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Triangle);
            Some((64, 64, img.into_raw()))
        })();
        AVATAR_DONE.lock().unwrap().push((id, res));
    });
}

impl Social {
    /// ユーザー id のアイコンがあれば (幅, 高さ, RGBA) を返す。なければ取得を始めて None
    pub fn avatar(&mut self, id: u64) -> Option<&(u32, u32, Vec<u8>)> {
        if !self.avatars.contains_key(&id) {
            self.avatars.insert(id, None);
            unsafe {
                let a = api();
                let mut u = zero1();
                if (a.Client_GetUser)(&mut *self.client, id, &mut u) {
                    let mut d = empty_ds();
                    // 動くアイコン (gif) は使わず、静止画 (png)
                    (a.UserHandle_AvatarUrl)(&mut u, 2, 2, &mut d);
                    let url = to_string(d);
                    if !d.ptr.is_null() {
                        (a.Free)(d.ptr as *mut c_void);
                    }
                    (a.UserHandle_Drop)(&mut u);
                    if !url.is_empty() {
                        fetch_avatar(id, url);
                    }
                }
            }
        }
        self.avatars.get(&id).and_then(|o| o.as_ref())
    }

    pub fn me_id(&self) -> u64 {
        self.me_id
    }

    /// 取得が終わったアイコンを取り込む (update から呼ぶ)
    fn collect_avatars(&mut self) {
        let done: Vec<_> = std::mem::take(&mut *AVATAR_DONE.lock().unwrap());
        for (id, img) in done {
            self.avatars.insert(id, img);
        }
    }
}

impl Social {
    /// ロビーに参加する (idx: 0..4 = テキストチャンネル、100 + n = ボイスの部屋 n)
    fn create_or_join(&mut self, idx: usize) {
        let secret = if idx >= 100 { format!("kawaiicyber-vc-{}-v1", idx - 100 + 1) } else { format!("kawaiicyber-ch-{}-v1", CHAN_KEYS[idx.min(N_CHAN - 1)]) };
        unsafe { (api().Client_CreateOrJoinLobby)(&mut *self.client, ds(&secret), cb_lobby as P, std::ptr::null(), idx as Ud) };
    }

    /// そのチャンネルにまだ入っていなければ、待ち行列の先頭に移す (選んだチャンネルをすぐ使えるように)
    pub fn prioritize_chan(&mut self, chan: usize) {
        if chan < N_CHAN && self.chan[chan] == 0 && !self.join_q.front().map(|f| *f == chan).unwrap_or(false) {
            self.join_q.retain(|i| *i != chan);
            self.join_q.push_front(chan);
        }
    }

    /// そのチャンネルに参加済みか
    pub fn chan_joined(&self, chan: usize) -> bool {
        chan < N_CHAN && self.chan[chan] != 0
    }
}

impl Social {
    /// 通話中のユーザーのミュート・スピーカーミュートの状態: (マイクミュート, スピーカーミュート)
    fn voice_state(&mut self, id: u64) -> (bool, bool) {
        let Some(call) = self.call.as_mut() else { return (false, false) };
        unsafe {
            let a = api();
            let mut h = zero1();
            if (a.Call_GetVoiceStateHandle)(&mut **call, id, &mut h) {
                let r = ((a.VoiceStateHandle_SelfMute)(&mut h), (a.VoiceStateHandle_SelfDeaf)(&mut h));
                (a.VoiceStateHandle_Drop)(&mut h);
                r
            } else {
                (false, false)
            }
        }
    }
}
