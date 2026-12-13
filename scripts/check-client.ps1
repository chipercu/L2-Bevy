$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
Write-Host "[l2-bevy] Format Rust sources"
cargo fmt --all
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu
exit $LASTEXITCODE
