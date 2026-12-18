//! ユーザー設定。%APPDATA%\kawaiicyber\settings.txt に保存する
use macroquad::prelude::KeyCode;
use std::sync::Mutex;

#[derive(Clone, Copy)]
pub struct Settings {
    /// 音補正 (ms)。+ = 音が遅れて聞こえる環境。ノーツの時計をその分遅らせる
    pub offset_ms: i32,
    /// 音量 0..=100
    pub volume: u32,
    /// ヒット音の音量 0..=100
    pub hit_volume: u32,
    /// メニューの効果音の音量 0..=100
    pub sfx_volume: u32,
    /// ノーツ速度 (10 倍した値。65 = 6.5)
    pub speed10: u32,
    /// 画質 0=低 1=中 2=高
    pub quality: u8,
    /// 表示 0=ウィンドウ 1=ボーダーレス 2=全画面
    pub display: u8,
    /// 起動したときにロビーで流す曲をランダムにする
    pub random_start: bool,
    /// 曲が終わったら次の曲へ進む (オフなら同じ曲をくり返す)
    pub auto_next: bool,
    /// FPS を画面に出す
    pub show_fps: bool,
    /// プレイ中の背景を暗くする度合い 0..=100
    pub bg_dim: u32,
    /// プレイ中に判定の文字 (PERFECT など) を出す
    pub show_judge: bool,
    /// ロビーの背景がマウスで少し動く (視差)
    pub parallax: bool,
    /// ウィンドウ表示のときの解像度 (display::RESOLUTIONS の番号。0 = いまのまま)
    pub resolution: u8,
    /// プレイ開始のとき、レーンにキー割り当ての文字をうっすら出す
    pub show_keys: bool,
    /// FPS の上限 (display::FPS_CAPS の番号。0 = 制限なし)
    pub fps_cap: u8,
    /// アンチエイリアス (0 = なし, 1 = 2 倍, 2 = 4 倍)。次に起動したときから効く
    pub msaa: u8,
    /// 曲選択の左下のビジュアライザー
    pub visualizer: bool,
    /// ウィンドウのフォーカスが外れたら、曲の音量を下げる
    pub dim_unfocused: bool,
    /// Discord のアクティビティに、いまの画面や曲を出す
    pub discord_presence: bool,
    /// レーン S D F J K L のキー割り当て
    pub keys: [KeyCode; 6],
}

static S: Mutex<Settings> = Mutex::new(Settings {
    offset_ms: 0,
    volume: 80,
    hit_volume: 70,
    sfx_volume: 70,
    speed10: 65,
    quality: 2,
    display: 0,
    random_start: true,
    auto_next: true,
    show_fps: false,
    bg_dim: 40,
    show_judge: true,
    parallax: true,
    resolution: 0,
    show_keys: true,
    fps_cap: 0,
    msaa: 2,
    visualizer: true,
    dim_unfocused: true,
    discord_presence: true,
    keys: [KeyCode::S, KeyCode::D, KeyCode::F, KeyCode::J, KeyCode::K, KeyCode::L],
});

pub fn get() -> Settings {
    *S.lock().unwrap()
}

pub fn set(f: impl FnOnce(&mut Settings)) {
    f(&mut S.lock().unwrap());
    save();
}

fn path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var("APPDATA").ok()?).join("kawaiicyber").join("settings.txt"))
}

pub fn load() {
    let Some(p) = path() else { return };
    let Ok(text) = std::fs::read_to_string(p) else { return };
    let mut s = S.lock().unwrap();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(' ') else { continue };
        let v = v.trim();
        let b = |d: bool| v.parse::<u8>().map(|x| x != 0).unwrap_or(d);
        match k {
            "offset_ms" => s.offset_ms = v.parse().unwrap_or(0).clamp(-500, 500),
            "volume" => s.volume = v.parse().unwrap_or(80).min(100),
            "hit_volume" => s.hit_volume = v.parse().unwrap_or(70).min(100),
            "sfx_volume" => s.sfx_volume = v.parse().unwrap_or(70).min(100),
            "speed10" => s.speed10 = v.parse().unwrap_or(65).clamp(20, 200),
            "quality" => s.quality = v.parse().unwrap_or(2).min(2),
            "display" => s.display = v.parse().unwrap_or(0).min(2),
            "random_start" => s.random_start = b(true),
            "auto_next" => s.auto_next = b(true),
            "show_fps" => s.show_fps = b(false),
            "bg_dim" => s.bg_dim = v.parse().unwrap_or(40).min(100),
            "show_judge" => s.show_judge = b(true),
            "parallax" => s.parallax = b(true),
            "resolution" => s.resolution = v.parse().unwrap_or(0).min(crate::display::RESOLUTIONS.len() as u8 - 1),
            "show_keys" => s.show_keys = b(true),
            "fps_cap" => s.fps_cap = v.parse().unwrap_or(0).min(crate::display::FPS_CAPS.len() as u8 - 1),
            "msaa" => s.msaa = v.parse().unwrap_or(2).min(2),
            "visualizer" => s.visualizer = b(true),
            "dim_unfocused" => s.dim_unfocused = b(true),
            "discord_presence" => s.discord_presence = b(true),
            "keys" => {
                let ks: Vec<KeyCode> = v.split_whitespace().filter_map(key_from_name).collect();
                if ks.len() == 6 {
                    s.keys.copy_from_slice(&ks);
                }
            }
            _ => {}
        }
    }
}

fn save() {
    let Some(p) = path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let s = get();
    let text = format!(
        "offset_ms {}\nvolume {}\nhit_volume {}\nsfx_volume {}\nspeed10 {}\nquality {}\ndisplay {}\nrandom_start {}\nauto_next {}\nshow_fps {}\nbg_dim {}\nshow_judge {}\nparallax {}\nresolution {}\nshow_keys {}\nfps_cap {}\nmsaa {}\nvisualizer {}\ndim_unfocused {}\ndiscord_presence {}\nkeys {}\n",
        s.offset_ms, s.volume, s.hit_volume, s.sfx_volume, s.speed10, s.quality, s.display, s.random_start as u8, s.auto_next as u8, s.show_fps as u8, s.bg_dim, s.show_judge as u8, s.parallax as u8, s.resolution, s.show_keys as u8, s.fps_cap, s.msaa, s.visualizer as u8, s.dim_unfocused as u8, s.discord_presence as u8, s.keys.iter().map(|k| key_name(*k)).collect::<Vec<_>>().join(" ")
    );
    let _ = std::fs::write(p, text);
}

pub fn volume() -> f32 {
    get().volume as f32 / 100.0
}

pub fn sfx_volume() -> f32 {
    get().sfx_volume as f32 / 100.0
}

/// ノーツが流れる速さ (画面上の単位/秒)。設定値 6.5 が標準 (= 16.25)
pub fn note_speed() -> f32 {
    get().speed10 as f32 / 10.0 * 2.5
}

/// 割り当てできるキーと、保存・表示に使う名前
const KEY_TABLE: &[(KeyCode, &str)] = &[
    (KeyCode::A, "A"), (KeyCode::B, "B"), (KeyCode::C, "C"), (KeyCode::D, "D"), (KeyCode::E, "E"), (KeyCode::F, "F"), (KeyCode::G, "G"),
    (KeyCode::H, "H"), (KeyCode::I, "I"), (KeyCode::J, "J"), (KeyCode::K, "K"), (KeyCode::L, "L"), (KeyCode::M, "M"), (KeyCode::N, "N"),
    (KeyCode::O, "O"), (KeyCode::P, "P"), (KeyCode::Q, "Q"), (KeyCode::R, "R"), (KeyCode::S, "S"), (KeyCode::T, "T"), (KeyCode::U, "U"),
    (KeyCode::V, "V"), (KeyCode::W, "W"), (KeyCode::X, "X"), (KeyCode::Y, "Y"), (KeyCode::Z, "Z"),
    (KeyCode::Key0, "0"), (KeyCode::Key1, "1"), (KeyCode::Key2, "2"), (KeyCode::Key3, "3"), (KeyCode::Key4, "4"),
    (KeyCode::Key5, "5"), (KeyCode::Key6, "6"), (KeyCode::Key7, "7"), (KeyCode::Key8, "8"), (KeyCode::Key9, "9"),
    (KeyCode::Comma, ","), (KeyCode::Period, "."), (KeyCode::Slash, "/"), (KeyCode::Semicolon, ";"), (KeyCode::Apostrophe, "'"),
    (KeyCode::LeftBracket, "["), (KeyCode::RightBracket, "]"), (KeyCode::Minus, "-"), (KeyCode::Equal, "="),
    (KeyCode::Left, "←"), (KeyCode::Right, "→"), (KeyCode::Up, "↑"), (KeyCode::Down, "↓"),
];

/// キーの表示名 (割り当てできないキーは "?")
pub fn key_name(k: KeyCode) -> &'static str {
    KEY_TABLE.iter().find(|(c, _)| *c == k).map(|(_, n)| *n).unwrap_or("?")
}

fn key_from_name(n: &str) -> Option<KeyCode> {
    KEY_TABLE.iter().find(|(_, s)| *s == n).map(|(c, _)| *c)
}

/// 割り当てできるキーか
pub fn key_ok(k: KeyCode) -> bool {
    KEY_TABLE.iter().any(|(c, _)| *c == k)
}

/// レーンのキー: 0..=5 は設定、6 は SPACE
pub fn lane_keys() -> [KeyCode; 7] {
    let k = get().keys;
    [k[0], k[1], k[2], k[3], k[4], k[5], KeyCode::Space]
}
