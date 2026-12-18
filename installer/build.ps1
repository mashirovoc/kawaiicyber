# インストーラーを作る: ゲームのリリースを作り直して、payload.zip にまとめ、インストーラー (自作) をビルドして out/ に置く
$root = Split-Path $PSScriptRoot -Parent
& "$root/release/build.ps1"
if ($LASTEXITCODE -ne 0) { exit 1 }
$rel = "$root/release/kawaiicyber"
$zip = "$PSScriptRoot/payload.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path "$rel/kawaiicyber.exe", "$rel/discord_partner_sdk.dll", "$rel/discord_krisp.dll" -DestinationPath $zip -CompressionLevel Optimal
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { exit 1 }
$ver = (Select-String -Path "$root/dev/Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
New-Item -ItemType Directory -Force out | Out-Null
Copy-Item target/release/kawaiicyber-setup.exe "out/KAWAIICYBER-Setup-$ver.exe" -Force
Write-Host "installer/out/KAWAIICYBER-Setup-$ver.exe を作りました"
