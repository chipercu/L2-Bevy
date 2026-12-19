param([switch]$Only, [switch]$LocalBsp)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$server = $null
$assetTools = $null
try {
    if (!$env:VITE_DEV_PORT) { $env:VITE_DEV_PORT = '8030' }
    if (!$env:VITE_PUBLIC_PORT) { $env:VITE_PUBLIC_PORT = '443' }
    if (!$env:VITE_PUBLIC_HOST) { $env:VITE_PUBLIC_HOST = 'fuzzy-app.ru' }
    if (!$env:VITE_READY_TIMEOUT_SEC) { $env:VITE_READY_TIMEOUT_SEC = '60' }
    $port = [int]$env:VITE_DEV_PORT
    $timeout = [int]$env:VITE_READY_TIMEOUT_SEC
    if ($port -lt 1 -or $port -gt 65535 -or $timeout -lt 1) { throw 'Invalid port or timeout' }
    $node = (Get-Command node -ErrorAction Stop).Source
    if (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue) { throw "Port $port is busy. Stop the previous server first." }
    $serverArgs = @('scripts/serve.mjs')
    if ($LocalBsp) {
        $url = "http://127.0.0.1:$port/"
        $serverArgs += '--local-bsp'
        foreach ($file in 'visual-solids.bsv1','visual-surfaces.bsv1','diagnostic-collision.bci1','surface-triangles.bscsv') {
            $path = "assets/world/bsp/visual-preview/$file"
            if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing $path. See docs/INTELLIJ_IDEA.md" }
        }
    } else {
        $publicPort = [int]$env:VITE_PUBLIC_PORT
        if ($publicPort -lt 1 -or $publicPort -gt 65535) { throw 'Invalid public port' }
        $url = 'https://' + $env:VITE_PUBLIC_HOST + $(if ($publicPort -ne 443) { ':' + $publicPort }) + '/'
        $sslDir = $env:VITE_SSL_DIR
        if (!$sslDir) { $sslDir = 'C:/Users/chipe/Desktop/SSL-SERT/ssl-fuzzy-app' }
        foreach ($cert in @('certificate.key','certificate.crt','certificate_ca.crt')) {
            if (!(Test-Path -LiteralPath (Join-Path $sslDir $cert) -PathType Leaf)) { throw "Missing TLS file: $cert in $sslDir" }
        }
    }
    Write-Host '[l2-bevy] Check JavaScript syntax'
    foreach ($module in (Get-ChildItem -Path web,scripts -Filter *.mjs -File -Recurse)) {
        & $node --check $module.FullName
        if ($LASTEXITCODE -ne 0) { throw "JavaScript syntax check failed: $($module.FullName)" }
    }
    if (!$Only) {
        Write-Host "[l2-bevy] Format Rust sources"
        cargo fmt --all
        if ($LASTEXITCODE -ne 0) { throw "Formatting failed (exit $LASTEXITCODE)" }
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-web.ps1 -Profile web-dev
        if ($LASTEXITCODE -ne 0) { throw "Build failed (exit $LASTEXITCODE)" }
    }
    foreach ($file in @('web/pkg/l2_bevy.js','web/pkg/l2_bevy_bg.wasm')) {
        if (!(Test-Path $file -PathType Leaf)) { throw "Missing build output: $file" }
    }
    $server = Start-Process -FilePath $node -ArgumentList $serverArgs -WorkingDirectory (Get-Location).Path -NoNewWindow -PassThru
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
    if ($LocalBsp) {
        Write-Host '[l2-bevy] Local BSP editor only'
    } elseif (!(Get-NetTCPConnection -LocalPort 8031 -State Listen -ErrorAction SilentlyContinue)) {
        $assetTools = Start-Process -FilePath $node -ArgumentList 'scripts/asset-tools.mjs' -WorkingDirectory (Get-Location).Path -NoNewWindow -PassThru
    } else {
        Write-Warning 'Asset Compiler port 8031 is busy; local service not started.'
    }
    Write-Host "[l2-bevy] Ready: $url (PID $($server.Id))"
    & (Join-Path $PSScriptRoot 'open-client-browser.ps1') -Url $url
    while (!$server.WaitForExit(500)) {}
    exit $server.ExitCode
} catch {
    Write-Host "[l2-bevy] ERROR: $_" -ForegroundColor Red
    exit 1
} finally {
    if ($null -ne $assetTools) {
        $assetTools.Refresh()
        if (!$assetTools.HasExited) { Stop-Process -Id $assetTools.Id -ErrorAction SilentlyContinue }
        $assetTools.Dispose()
    }
    if ($null -ne $server) {
        $server.Refresh()
        if (!$server.HasExited) { Stop-Process -Id $server.Id -ErrorAction SilentlyContinue }
        $server.Dispose()
    }
}
