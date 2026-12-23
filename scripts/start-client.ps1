param([switch]$Only, [switch]$SkipTests)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& (Join-Path $PSScriptRoot 'build-asset-index.ps1') -IfMissing
if (!$?) { throw 'Native tools build failed' }
function Run-Step($Name, [scriptblock]$Action) {
    Write-Host "[l2-bevy] $Name" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) { throw "$Name failed (exit $LASTEXITCODE)" }
}
try {
    if (!$env:VITE_DEV_PORT) { $env:VITE_DEV_PORT = '8030' }
    if (!$env:VITE_PUBLIC_PORT) { $env:VITE_PUBLIC_PORT = '443' }
    if (!$env:VITE_PUBLIC_HOST) { $env:VITE_PUBLIC_HOST = 'fuzzy-app.ru' }
    if (!$env:VITE_READY_TIMEOUT_SEC) { $env:VITE_READY_TIMEOUT_SEC = '60' }
    $port = [int]$env:VITE_DEV_PORT
    $publicPort = [int]$env:VITE_PUBLIC_PORT
    $timeout = [int]$env:VITE_READY_TIMEOUT_SEC
    if ($port -lt 1 -or $port -gt 65535 -or $publicPort -lt 1 -or $publicPort -gt 65535 -or $timeout -lt 1) { throw 'Invalid port or timeout' }
    $url = 'https://' + $env:VITE_PUBLIC_HOST + $(if ($publicPort -ne 443) { ':' + $publicPort }) + '/'
    if (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue) { throw "Port $port is busy. Close the previous client/server window and retry. No process was stopped automatically." }
    $sslDir = $env:VITE_SSL_DIR
    if (!$sslDir) { $sslDir = 'C:/Users/chipe/Desktop/SSL-SERT/ssl-fuzzy-app' }
    foreach ($cert in @('certificate.key','certificate.crt','certificate_ca.crt')) { if (!(Test-Path -LiteralPath (Join-Path $sslDir $cert) -PathType Leaf)) { throw "Missing TLS file: $cert in $sslDir" } }
    if (!$Only) {
        Run-Step 'Build WASM / WebGPU (web-dev)' { powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-web.ps1 -Profile web-dev }
    }
    foreach ($file in @('web/pkg/l2_bevy.js','web/pkg/l2_bevy_bg.wasm')) { if (!(Test-Path $file -PathType Leaf)) { throw "Missing build output: $file" } }
    $server = Start-Process -WindowStyle Hidden -FilePath '.\.local\editor-tools\l2-build.exe' -ArgumentList 'dev' -WorkingDirectory (Get-Location).Path -PassThru
    $deadline = (Get-Date).AddSeconds($timeout)
    while ((Get-Date) -lt $deadline) {
        $server.Refresh()
        if ($server.HasExited) { throw "Server exited: $($server.ExitCode)" }
        $listener = Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue | Where-Object OwningProcess -eq $server.Id
        if ($listener) { Write-Host "[l2-bevy] Ready: $url"; & (Join-Path $PSScriptRoot 'open-client-browser.ps1') -Url $url; exit 0 }
        Start-Sleep -Seconds 1
    }
    throw "Server readiness timeout. Check server process (PID $($server.Id))."
} catch {
    Write-Host "[l2-bevy] ERROR: $_" -ForegroundColor Red
    exit 1
}
