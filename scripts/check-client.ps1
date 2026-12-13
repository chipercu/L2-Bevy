$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu
exit $LASTEXITCODE
