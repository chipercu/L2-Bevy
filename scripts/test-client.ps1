$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-ide-configurations.ps1
if ($LASTEXITCODE) { exit $LASTEXITCODE }
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-asset-index.ps1 -Test
if ($LASTEXITCODE) { exit $LASTEXITCODE }
foreach ($module in (Get-ChildItem -Path web,scripts -Filter *.mjs -File -Recurse)) {
    & node --check $module.FullName
    if ($LASTEXITCODE) { throw "JavaScript syntax check failed: $($module.FullName)" }
}
node --test tools/l2-world-extractor/character-audit.test.mjs tools/l2-world-extractor/character-glb.test.mjs
if ($LASTEXITCODE) { exit $LASTEXITCODE }
node --test scripts/test-audit-wasm.mjs scripts/test-l2pack-compiler.mjs scripts/test-publisher-preflight.mjs scripts/test-asset-cache.mjs scripts/test-production.mjs
if ($LASTEXITCODE) { exit $LASTEXITCODE }
node --test scripts/build-assets.test.mjs scripts/material-stream.test.mjs scripts/texture-pipeline.test.mjs scripts/content-tree.test.mjs scripts/import-plan.test.mjs scripts/terrain-mips.test.mjs scripts/editor-layout.test.mjs scripts/test-bsp-local.mjs tools/bsp-edit.test.mjs tools/bsp-selection.test.mjs tools/mesh-gizmo.test.mjs tools/bsp-scene.test.mjs tools/l2-world-extractor/static-mesh.test.mjs tools/l2-world-extractor/static-glb.test.mjs scripts/terrain-world.test.mjs
if ($LASTEXITCODE) { exit $LASTEXITCODE }
& (Join-Path $PSScriptRoot 'test-build-cache.ps1')
try {
    & (Join-Path $PSScriptRoot 'maintain-build-cache.ps1') -Apply -Daily
} catch {
    Write-Warning "Cache maintenance skipped: $_"
}
Write-Host "[l2-bevy] Format Rust sources"
cargo fmt --all
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if (!$env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '8' }
# IDEA supplies the full rustc path. Switching RUSTC between that value and
# an unset variable invalidates cpufeatures and its native Bevy dependents.
$previousRustc = $env:RUSTC
try {
    if (!$previousRustc) {
        $env:RUSTC = (Get-Command rustc.exe -CommandType Application | Select-Object -First 1).Source
    }
    cargo check --locked --all-targets
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    # Only bsp_preview currently has example tests. Type-check all other examples above.
    cargo test --locked --tests --example bsp_preview
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo test --locked --doc
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    $env:RUSTC = $previousRustc
}
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu,editor-character
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu,game-client
exit $LASTEXITCODE
