param([ValidateSet('web-dev','release')][string]$Profile = 'release', [switch]$TerrainLow, [switch]$OptimizeWasm, [switch]$FullBevy)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& (Join-Path $PSScriptRoot 'build-asset-index.ps1') -IfMissing
if (!$?) { throw 'Native tools build failed' }
$env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
$lock = Get-Content Cargo.lock -Raw
$m = [regex]::Match($lock, '(?m)^name = "wasm-bindgen"\r?\nversion = "([^"\r\n]+)"')
if (!$m.Success) { throw 'wasm-bindgen missing from Cargo.lock' }
$required = $m.Groups[1].Value
$actual = & wasm-bindgen --version
if ($LASTEXITCODE -ne 0 -or "$actual".Trim() -ne "wasm-bindgen $required") { throw "Install: cargo install wasm-bindgen-cli --version $required --locked --force" }
# Always let Cargo check freshness, including dependencies and build scripts.
Write-Host "Building $Profile (Cargo incremental cache)"
$features = if ($TerrainLow) { 'webgpu,terrain-low' } else { 'webgpu' }
if ($Profile -eq 'release') { $features += ',game-client' }
else { $features += ',editor-character' }
if ($FullBevy) { $features += ',full-bevy' }
 $buildTimer = [Diagnostics.Stopwatch]::StartNew()
cargo build --locked --timings --profile $Profile --target wasm32-unknown-unknown --features $features
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host ("Cargo build: {0:N2} s" -f $buildTimer.Elapsed.TotalSeconds)
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$wasm = Join-Path $target "wasm32-unknown-unknown/$Profile/l2-bevy.wasm"
if (!(Test-Path $wasm -PathType Leaf)) { throw "Missing $wasm" }
$hash = (Get-FileHash $wasm -Algorithm SHA256).Hash
$optimizer = ''
if ($OptimizeWasm) {
    $optimizer = (& wasm-opt --version)
    if ($LASTEXITCODE -ne 0) { throw 'wasm-opt unavailable' }
}
# Release-only bindgen policy; preserve development diagnostics.
$bindgenPolicy = if ($Profile -eq 'release') { 'release-strip-debug-v1' } else { 'dev-default' }
$stamp = "$Profile|$required|$hash|$OptimizeWasm|$optimizer|$features|$bindgenPolicy"
$pkg = if ($Profile -eq 'release') { 'target/release-web/pkg' } else { 'web/pkg' }
$stampPath = Join-Path $pkg '.l2-build-stamp'
function Test-ReleaseWasm {
    if ($Profile -ne 'release') { return }
    & .\.local\editor-tools\l2-build.exe audit-wasm (Join-Path $pkg 'l2_bevy_bg.wasm')
    if ($LASTEXITCODE -ne 0) { throw 'Release WASM audit failed' }
}
if ((Test-Path $stampPath) -and (Test-Path (Join-Path $pkg 'l2_bevy.js')) -and (Test-Path (Join-Path $pkg 'l2_bevy_bg.wasm')) -and ((Get-Content $stampPath -Raw).Trim() -eq $stamp)) {
    Test-ReleaseWasm
    Write-Host 'WASM unchanged; skipping wasm-bindgen'
    Write-Host ('WASM: {0:N2} MiB' -f ((Get-Item (Join-Path $pkg 'l2_bevy_bg.wasm')).Length / 1MB))
    exit 0
}
# Invalidate the stamp before generating outputs; failed builds cannot be marked fresh.
New-Item -ItemType Directory -Force -Path $pkg | Out-Null
Remove-Item $stampPath -ErrorAction SilentlyContinue
$bindTimer = [Diagnostics.Stopwatch]::StartNew()
$bindgenArgs = @('--out-dir', $pkg, '--out-name', 'l2_bevy', '--target', 'web')
if ($Profile -eq 'release') { $bindgenArgs += @('--remove-name-section', '--remove-producers-section') }
$bindgenArgs += $wasm
& wasm-bindgen @bindgenArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($OptimizeWasm) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $before = (Get-Item (Join-Path $pkg 'l2_bevy_bg.wasm')).Length
    wasm-opt -O2 (Join-Path $pkg 'l2_bevy_bg.wasm') -o (Join-Path $pkg 'l2_bevy_bg.optimized.wasm')
    if ($LASTEXITCODE -ne 0) { throw 'wasm-opt failed' }
    Move-Item -Force (Join-Path $pkg 'l2_bevy_bg.optimized.wasm') (Join-Path $pkg 'l2_bevy_bg.wasm')
    Write-Host ("wasm-opt: {0:N2} s, {1:N2} -> {2:N2} MiB" -f $timer.Elapsed.TotalSeconds, ($before / 1MB), ((Get-Item (Join-Path $pkg 'l2_bevy_bg.wasm')).Length / 1MB))
}
Test-ReleaseWasm
Set-Content -Path $stampPath -Value $stamp -Encoding ASCII
Write-Host ("wasm-bindgen: {0:N2} s" -f $bindTimer.Elapsed.TotalSeconds)
Write-Host ("WASM: {0:N2} MiB" -f ((Get-Item (Join-Path $pkg 'l2_bevy_bg.wasm')).Length / 1MB))
Write-Host "Ready: $pkg ($Profile)"
