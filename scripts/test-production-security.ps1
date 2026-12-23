# Run only synthetic security fixtures; never publish or activate real releases.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& (Join-Path $PSScriptRoot 'build-asset-index.ps1') -IfMissing
if (!$?) { throw 'Native tools build failed' }
foreach ($name in @('L2_RELEASE_SIGNING_KEY','L2_RELEASE_PUBLIC_KEY','L2_PRODUCTION_STATE','L2_PRODUCTION_STAGE','L2_RELEASE_SEQUENCE','L2_BACKEND_OWNER_PID','L2_PRODUCTION_PORT')) {
    Remove-Item "Env:$name" -ErrorAction SilentlyContinue
}
& node --test scripts/test-production.mjs
exit $LASTEXITCODE
