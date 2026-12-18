# dev

開発用のソース一式 (Cargo.toml / src / assets / vendor)。環境変数 (`KC_*`) のメモ。

起動: `dev/` で `cargo run --release`。譜面は、`dev/scores/` (配布版は exe の隣の `scores/`)。

| 変数 | 内容 |
|---|---|
| `KC_SCENE` | 開く画面: title / select / selectedit / play / edit / result / settings |
| `KC_SONG` | 曲の番号 |
| `KC_SHOT` / `KC_SHOT_AT` | スクリーンショットの保存先 / 撮るフレーム (秒) |
| `KC_MUTE` | 音を消す |
| `KC_SCORE_DIR` | 譜面フォルダの場所を差し替える (テスト用) |
| `KC_CHAT` / `KC_CHAT_LOGIN` / `KC_CHAT_SAY` / `KC_CHAT_VC` | チャットを開く / 自動ログイン / 発言 (`\|\|` 区切り) / ボイスに入る |
| `KC_DISCORD_DEBUG` | Discord のログを出す |
| `KC_SETTINGS` / `KC_SETCAT` | 設定画面 / カテゴリ |
| `KC_SEEK` / `KC_COMBO` / `KC_2D` | プレイ画面の確認用 |
