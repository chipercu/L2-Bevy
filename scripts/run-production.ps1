$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (!$env:L2_PRODUCTION_STATE) { throw 'Set L2_PRODUCTION_STATE to the external activation state directory' }
if (!$env:L2_RELEASE_PUBLIC_KEY) { throw 'Set L2_RELEASE_PUBLIC_KEY to the trusted public key file' }
$port = 8032
if ($env:L2_PRODUCTION_PORT) { $port = [int]$env:L2_PRODUCTION_PORT }
if (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue) {
    throw "Production port $port already occupied. Use Hot Deploy for a running backend."
}
Remove-Item Env:L2_RELEASE_SIGNING_KEY -ErrorAction SilentlyContinue
$env:L2_BACKEND_OWNER_PID = [string]$PID
& node scripts/serve-production.mjs $env:L2_PRODUCTION_STATE $env:L2_RELEASE_PUBLIC_KEY
exit $LASTEXITCODE
