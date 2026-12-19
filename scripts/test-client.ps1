$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-ide-configurations.ps1
if ($LASTEXITCODE) { exit $LASTEXITCODE }
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-asset-index.ps1 -Test
if ($LASTEXITCODE) { exit $LASTEXITCODE }
node --test scripts/editor-layout.test.mjs scripts/test-bsp-local.mjs tools/bsp-edit.test.mjs tools/bsp-selection.test.mjs tools/bsp-scene.test.mjs tools/l2-world-extractor/static-mesh.test.mjs tools/l2-world-extractor/static-glb.test.mjs
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Write-Host "[l2-bevy] Format Rust sources"
cargo fmt --all
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo check --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
# Linking many Bevy examples concurrently exhausts Windows commit space.
if (!$env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '2' }
cargo test --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu,game-client
exit $LASTEXITCODE
