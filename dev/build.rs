// Windows の exe にアイコンを埋め込む (エクスプローラー・タスクバー・ショートカットに出る)。
// Discord Social SDK の DLL (チャット・ボイスチャット用) を、exe の隣へコピーする。
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=vendor/discord_social_sdk/bin/release");
    #[cfg(windows)]
    {
        let _ = embed_resource::compile("icon.rc", embed_resource::NONE);
    }
    // OUT_DIR = target/<profile>/build/<crate>-<hash>/out → 3 つ上が exe のあるフォルダ
    if let Ok(out) = std::env::var("OUT_DIR") {
        let out = std::path::PathBuf::from(out);
        if let Some(dest) = out.ancestors().nth(3) {
            let src = std::path::Path::new("vendor/discord_social_sdk/bin/release");
            if let Ok(rd) = std::fs::read_dir(src) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("dll") {
                        let _ = std::fs::copy(&p, dest.join(p.file_name().unwrap()));
                    }
                }
            }
        }
    }
}
