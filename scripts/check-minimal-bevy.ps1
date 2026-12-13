$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$root = (Get-Location).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("l2-bevy-minimal-" + [Guid]::NewGuid().ToString('N'))
$out = Join-Path $root 'target/dependency-audit'
New-Item -ItemType Directory -Force $out | Out-Null
git worktree add --detach $work HEAD
if ($LASTEXITCODE -ne 0) { throw 'Cannot create isolated worktree' }
Push-Location $work
try {
    $manifest = Get-Content Cargo.toml -Raw
    $old = 'bevy = { version = "0.19", features = ["free_camera"] }'
    $new = 'bevy = { version = "0.19", default-features = false, features = ["default_app", "std", "async_executor", "multi_threaded", "bevy_winit", "x11", "3d_bevy_render", "2d_bevy_render", "ui_bevy_render", "default_font", "bevy_gizmos_render", "free_camera", "ktx2", "zstd_rust", "png", "tonemapping_luts", "smaa_luts", "hdr"] }'
    if (!$manifest.Contains($old)) { throw 'Unexpected Bevy declaration' }
    $manifest = $manifest.Replace($old, $new)
    $manifest = $manifest.Replace('default = []', 'default = []' + [Environment]::NewLine + 'full-bevy = ["bevy/default"]')
    [IO.File]::WriteAllText((Join-Path $work 'Cargo.toml'), $manifest)
    $env:RUSTFLAGS = '--cfg getrandom_backend="wasm_js"'
    $env:CARGO_TARGET_DIR = Join-Path $root 'target/minimal-bevy'
    # Resolve against the existing lock, without cargo update.
    cargo tree --offline --target wasm32-unknown-unknown --features webgpu -e features | Set-Content -Encoding UTF8 (Join-Path $out 'minimal-features.txt')
    if ($LASTEXITCODE -ne 0) { throw 'Minimal feature resolution failed' }
    # Windows PowerShell treats redirected native stderr as ErrorRecord.
    $previousPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        cargo check --locked --offline --profile web-dev --target wasm32-unknown-unknown --features webgpu 2>&1 | ForEach-Object { $_.ToString() } | Tee-Object -FilePath (Join-Path $out 'minimal-check.txt')
        $cargoExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previousPreference
    }
    if ($cargoExit -ne 0) { throw "Minimal WASM check failed (exit $cargoExit)" }
    Copy-Item Cargo.toml (Join-Path $out 'minimal-Cargo.toml')
    Copy-Item Cargo.lock (Join-Path $out 'minimal-Cargo.lock')
    Write-Host "Candidate validated; reports: $out"
} finally {
    Pop-Location
    git worktree remove --force $work
}
