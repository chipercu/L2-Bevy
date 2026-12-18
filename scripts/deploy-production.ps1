param([switch]$Hot,[switch]$L2Pack)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
# Read current user settings even when IDEA inherited an older environment.
foreach ($name in @('L2_RELEASE_SIGNING_KEY','L2_RELEASE_PUBLIC_KEY','L2_PRODUCTION_STATE','L2_PRODUCTION_STAGE')) {
    $value = [Environment]::GetEnvironmentVariable($name,'User')
    if (!$value) { $value = [Environment]::GetEnvironmentVariable($name) }
    if (!$value) { throw "Set $name locally before deployment" }
    [Environment]::SetEnvironmentVariable($name,$value,'Process')
}
$parent = Split-Path $env:L2_PRODUCTION_STAGE -Parent
if (!(Test-Path -LiteralPath $parent -PathType Container)) { throw 'Release parent directory missing' }
$lock = Join-Path $env:L2_PRODUCTION_STATE 'deploy.lock'
New-Item -ItemType Directory -Path $lock -ErrorAction Stop | Out-Null
$locked = $true
try {
    $max = [long]0
    foreach ($name in @('active.json','accepted.json')) {
        $file = Join-Path $env:L2_PRODUCTION_STATE $name
        if (Test-Path -LiteralPath $file) {
            $record = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json
            $max = [Math]::Max($max,[long]$record.sequence)
        }
    }
    foreach ($dir in Get-ChildItem -LiteralPath $parent -Directory) {
        if ($dir.Name -match '^release-([0-9]+)$') { $max = [Math]::Max($max,[long]$Matches[1]) }
    }
    $descriptor = 'target/release-web/distribution/release.signed.json'
    if (Test-Path -LiteralPath $descriptor) {
        $envelope = Get-Content -LiteralPath $descriptor -Raw | ConvertFrom-Json
        $payload = $envelope.payload | ConvertFrom-Json
        $max = [Math]::Max($max,[long]$payload.sequence)
    }
    $env:L2_RELEASE_SEQUENCE = [string]($max+1)
    $env:L2_PRODUCTION_STAGE = Join-Path $parent ('release-{0:D4}' -f ($max+1))
    $port = 8032
    if ($env:L2_PRODUCTION_PORT) { $port = [int]$env:L2_PRODUCTION_PORT }
    $url = "http://127.0.0.1:$port/"
    $listeners = @(Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue)
    $identity = & node -e "const f=require('fs'),c=require('crypto'); console.log(c.createHash('sha256').update(JSON.stringify([f.realpathSync(process.argv[1]),f.readFileSync(process.argv[2]).toString('hex')])).digest('hex'))" $env:L2_PRODUCTION_STATE $env:L2_RELEASE_PUBLIC_KEY
    if ($LASTEXITCODE -ne 0) { throw 'Cannot determine backend identity' }
    if ($Hot) {
        if (!$listeners.Count) { throw 'Start Production before Hot Deploy' }
        $probe = Invoke-WebRequest -Uri $url -Method Head -UseBasicParsing -TimeoutSec 5
        if ($probe.Headers['X-L2-Backend-Identity'] -ne $identity) { throw 'Backend state/key identity mismatch' }
        $pidBefore = @($listeners | Select-Object -ExpandProperty OwningProcess -Unique)
        if ($pidBefore.Count -ne 1) { throw 'Ambiguous backend listener' }
    } elseif ($listeners.Count) { throw 'For an existing backend, rerun deploy-production.ps1 with -Hot and the same packaging options.' }
    foreach ($step in @('publish-production.ps1','activate-production.ps1')) {
        $stepArgs = @()
        if ($L2Pack -and $step -eq 'publish-production.ps1') { $stepArgs += '-L2Pack' }
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot $step) @stepArgs
        if ($LASTEXITCODE -ne 0) { throw "$step failed ($LASTEXITCODE)" }
    }
    if ($Hot) {
        for ($i=0; $i -lt 300; $i++) {
            $now = @(Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue | Select-Object -ExpandProperty OwningProcess -Unique)
            if ($now.Count -ne 1 -or $now[0] -ne $pidBefore[0]) { throw 'Backend listener changed during deployment' }
            try {
                $response = Invoke-WebRequest -Uri $url -Method Head -UseBasicParsing -TimeoutSec 2
                if ($response.Headers['X-L2-Backend-Identity'] -eq $identity -and $response.Headers['X-L2-Release-Sequence'] -eq $env:L2_RELEASE_SEQUENCE) {
                    & (Join-Path $PSScriptRoot 'open-client-browser.ps1') -Url $url
                    return
                }
            } catch {}
            Start-Sleep -Seconds 1
        }
        throw 'Hot activation timeout; inspect backend log and active state'
    }
    # Backend receives only public-key configuration, not the signing-key path.
    Remove-Item Env:L2_RELEASE_SIGNING_KEY
    $env:L2_BACKEND_OWNER_PID = [string]$PID
    $backend = Start-Process -FilePath 'node' -ArgumentList @('scripts/serve-production.mjs',('"' + $env:L2_PRODUCTION_STATE + '"'),('"' + $env:L2_RELEASE_PUBLIC_KEY + '"')) -NoNewWindow -PassThru
    try {
        $ready = $false
        for ($i=0; $i -lt 300; $i++) {
            if ($backend.HasExited) { throw 'Production backend exited' }
            try {
                $response = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 2
                if ($response.Headers['X-L2-Backend-Identity'] -eq $identity -and $response.Headers['X-L2-Release-Sequence'] -eq $env:L2_RELEASE_SEQUENCE) { $ready = $true; break }
            } catch {}
            Start-Sleep -Seconds 1
        }
        if (!$ready) { throw 'Production backend readiness timeout' }
        & (Join-Path $PSScriptRoot 'open-client-browser.ps1') -Url $url
        Remove-Item -LiteralPath $lock -ErrorAction Stop
        $locked = $false
        $backend.WaitForExit()
        if ($backend.ExitCode -ne 0) { throw "Backend exited ($($backend.ExitCode))" }
    } finally {
        if (!$backend.HasExited) { Stop-Process -Id $backend.Id -ErrorAction SilentlyContinue }
    }
} finally {
    if ($locked) { Remove-Item -LiteralPath $lock -ErrorAction SilentlyContinue }
}
