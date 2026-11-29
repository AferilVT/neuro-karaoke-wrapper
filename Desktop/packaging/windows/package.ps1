# Builds the Windows release: dist\NeuroKaraoke-<version>-windows-x64.exe. The exe installs
# itself for the current user on first run (Start menu, desktop shortcut, Apps & features,
# neurokaraoke:// links); see crates/nk-app/src/platform/installer.rs.
#
# Needs the MSVC Rust toolchain (rustup default stable-x86_64-pc-windows-msvc) and the Visual
# Studio C++ build tools. The exe isn't code-signed, so SmartScreen may warn on first run.
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
# Keep the builder's own paths (home folder, checkout, cargo cache) out of the exe.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$env:RUSTFLAGS = "$env:RUSTFLAGS --remap-path-prefix=$root=. --remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$env:USERPROFILE=~".Trim()

# cargo reports progress on stderr, which Windows PowerShell 5.1 would turn into a stopping
# error under 'Stop'; its exit code is what counts.
$ErrorActionPreference = 'Continue'
cargo build --release --locked -p nk-app
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$ErrorActionPreference = 'Stop'

New-Item -ItemType Directory -Force dist | Out-Null
$out = "dist\NeuroKaraoke-$version-windows-x64.exe"
Copy-Item target\release\neurokaraoke.exe $out -Force
Write-Output $out
