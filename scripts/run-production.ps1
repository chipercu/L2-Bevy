$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (!$env:L2_PRODUCTION_STAGE) { throw 'Set L2_PRODUCTION_STAGE to a completed external directory' }
& node scripts/serve-production.mjs $env:L2_PRODUCTION_STAGE
exit $LASTEXITCODE
