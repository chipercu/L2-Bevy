$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
foreach ($name in @('L2_PRODUCTION_STATE','L2_RELEASE_PUBLIC_KEY','L2_PRODUCTION_STAGE')) {
    if (![Environment]::GetEnvironmentVariable($name)) { throw "Set $name locally before activation" }
}
& node scripts/activate-production.mjs $env:L2_PRODUCTION_STATE $env:L2_RELEASE_PUBLIC_KEY $env:L2_PRODUCTION_STAGE
exit $LASTEXITCODE
