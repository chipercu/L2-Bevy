$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (!$env:L2_PRODUCTION_STATE) { throw 'Set L2_PRODUCTION_STATE to the external activation state directory' }
if (!$env:L2_RELEASE_PUBLIC_KEY) { throw 'Set L2_RELEASE_PUBLIC_KEY to the trusted public key file' }
& node scripts/serve-production.mjs $env:L2_PRODUCTION_STATE $env:L2_RELEASE_PUBLIC_KEY
exit $LASTEXITCODE
