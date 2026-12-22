param([switch]$Only, [switch]$LocalBsp, [switch]$Release)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$server = $null
try {
    if (!$env:VITE_DEV_PORT) { $env:VITE_DEV_PORT = '8030' }
    if ($LocalBsp -and $Release) { throw 'Choose one client mode' }
    if ($Release) {
        $env:VITE_DEV_PORT = if ($env:L2_PREVIEW_PORT) { $env:L2_PREVIEW_PORT } else { '8033' }
    }
    if (!$env:VITE_READY_TIMEOUT_SEC) { $env:VITE_READY_TIMEOUT_SEC = '60' }
    $port = [int]$env:VITE_DEV_PORT
    $timeout = [int]$env:VITE_READY_TIMEOUT_SEC
    if ($port -lt 1 -or $port -gt 65535 -or $timeout -lt 1) { throw 'Invalid port or timeout' }
    $node = (Get-Command node -ErrorAction Stop).Source
    if (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue) { throw "Port $port is busy. Stop the previous server first." }
    $serverExe = $node
    $serverArgs = @('scripts/serve.mjs')
    $profileName = if ($Release) { "release" } else { "web-dev" }
    if (!$Release) {
        $url = "http://127.0.0.1:$port/"
        $serverExe = Join-Path (Get-Location).Path '.local/editor-tools/l2-editor-server.exe'
        $serverArgs = @('--local-bsp')
        foreach ($file in 'visual-solids.bsv1','visual-surfaces.bsv1','diagnostic-collision.bci1','surface-triangles.bscsv','zones.bzp1') {
            $base = if (Test-Path -LiteralPath "content/Maps/17_22/BSP/base") { "content/Maps/17_22/BSP/base" } else { "assets/world/bsp/visual-preview" }
            $path = "$base/$file"
            if (!(Test-Path -LiteralPath $path -PathType Leaf)) { Write-Warning "BSP unavailable without $path. See docs/INTELLIJ_IDEA.md" }
        }
    } else {
        $url = "http://127.0.0.1:$port/"
        $serverArgs += '--local-release'
    }
    Write-Host '[l2-bevy] Check JavaScript syntax'
    foreach ($module in (Get-ChildItem -Path web,scripts -Filter *.mjs -File -Recurse)) {
        & $node --check $module.FullName
        if ($LASTEXITCODE -ne 0) { throw "JavaScript syntax check failed: $($module.FullName)" }
    }
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-asset-index.ps1
    if ($LASTEXITCODE) { throw 'Asset index failed' }
    & .\.local\editor-tools\l2-build.exe build --if-missing
    if ($LASTEXITCODE) { throw 'Building assets from Content failed' }
    if (!$Only) {
        try {
            & (Join-Path $PSScriptRoot 'maintain-build-cache.ps1') -Apply -Daily
        } catch {
            Write-Warning "Cache maintenance skipped: $_"
        }
        Write-Host "[l2-bevy] Format Rust sources"
        cargo fmt --all
        if ($LASTEXITCODE -ne 0) { throw "Formatting failed (exit $LASTEXITCODE)" }
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-web.ps1 -Profile $profileName
        if ($LASTEXITCODE -ne 0) { throw "Build failed (exit $LASTEXITCODE)" }
    }
    if ($Release) {
        & $node scripts/publish-assets.mjs --release --local-preview
        if ($LASTEXITCODE -ne 0) { throw 'Local release packaging failed' }
    } else {
        if ((Test-Path -LiteralPath 'content/.registry/registry.json') -and
            (!(Test-Path -LiteralPath 'assets/world/environment/sky.ktx2') -or
             !(Test-Path -LiteralPath 'assets/world/environment/lights.l2e'))) {
            & .\.local\editor-tools\asset-index.exe --build-environment
            if ($LASTEXITCODE -ne 0) { Write-Warning 'Environment unavailable. Using the basic sky.' }
        }
    }
    $pkg = if ($Release) { 'target/release-web/pkg' } else { 'web/pkg' }
    foreach ($file in @("$pkg/l2_bevy.js","$pkg/l2_bevy_bg.wasm")) {
        if (!(Test-Path $file -PathType Leaf)) { throw "Missing build output: $file" }
    }
    $server = Start-Process -FilePath $serverExe -ArgumentList $serverArgs -WorkingDirectory (Get-Location).Path -NoNewWindow -PassThru
    $deadline = (Get-Date).AddSeconds($timeout)
    $ready = $false
    while ((Get-Date) -lt $deadline) {
        $server.Refresh()
        if ($server.HasExited) { throw "Server exited: $($server.ExitCode)" }
        if (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue | Where-Object OwningProcess -eq $server.Id) {
            $ready = $true
            break
        }
        Start-Sleep -Milliseconds 500
    }
    if (!$ready) { throw 'Server readiness timeout' }
    Write-Host "[l2-bevy] Ready: $url (PID $($server.Id))"
    & (Join-Path $PSScriptRoot 'open-client-browser.ps1') -Url $url
    while (!$server.WaitForExit(500)) {}
    exit $server.ExitCode
} catch {
    Write-Host "[l2-bevy] ERROR: $_" -ForegroundColor Red
    exit 1
} finally {
    if ($null -ne $server) {
        $server.Refresh()
        if (!$server.HasExited) { Stop-Process -Id $server.Id -ErrorAction SilentlyContinue }
        $server.Dispose()
    }
}
