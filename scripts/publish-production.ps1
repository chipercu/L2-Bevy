param([switch]$L2Pack)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
foreach ($name in @('L2_RELEASE_SIGNING_KEY','L2_RELEASE_PUBLIC_KEY','L2_RELEASE_SEQUENCE','L2_PRODUCTION_STAGE')) {
    if (![Environment]::GetEnvironmentVariable($name)) { throw "Set $name locally before publishing" }
}
if (Test-Path -LiteralPath $env:L2_PRODUCTION_STAGE) { throw 'Choose a new production stage directory' }
if (!(Test-Path 'target/release-web/pkg/.l2-build-stamp' -PathType Leaf)) { throw 'Build Release first' }
$publishArgs = @('scripts/publish-assets.mjs','--release','--production')
if ($L2Pack) { $publishArgs += '--l2pack' }
& node @publishArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& node scripts/stage-production.mjs $env:L2_RELEASE_PUBLIC_KEY $env:L2_PRODUCTION_STAGE --production
exit $LASTEXITCODE
