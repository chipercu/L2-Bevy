$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (!$env:L2_PRODUCTION_STATE) { throw 'Set L2_PRODUCTION_STATE to the external activation state directory' }
$active = Get-Content -LiteralPath (Join-Path $env:L2_PRODUCTION_STATE 'active.json') -Raw | ConvertFrom-Json
if ($active.schema -ne 1 -or !$active.stage) { throw 'Invalid activation state' }
& node scripts/serve-production.mjs $active.stage
exit $LASTEXITCODE
