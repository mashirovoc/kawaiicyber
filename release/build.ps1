# 配布用のビルド: release/kawaiicyber/ に、exe・Discord の DLL・譜面フォルダを集める
$root = Split-Path $PSScriptRoot -Parent
Set-Location "$root/dev"
cargo build --release
$out = "$root/release/kawaiicyber"
New-Item -ItemType Directory -Force $out, "$out/scores" | Out-Null
Copy-Item target/release/kawaiicyber.exe $out -Force
Get-ChildItem vendor/discord_social_sdk/bin/release/*.dll | Copy-Item -Destination $out -Force
Write-Host "$out に置きました (scores フォルダに .kawaiicy を入れてください)"
