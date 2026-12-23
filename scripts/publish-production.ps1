param([switch]$L2Pack)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& (Join-Path $PSScriptRoot 'build-asset-index.ps1') -IfMissing
if (!$?) { throw 'Native tools build failed' }
foreach ($name in @('L2_RELEASE_SIGNING_KEY','L2_RELEASE_PUBLIC_KEY','L2_RELEASE_SEQUENCE','L2_PRODUCTION_STAGE')) {
    if (![Environment]::GetEnvironmentVariable($name)) { throw "Set $name locally before publishing" }
}
if (Test-Path -LiteralPath $env:L2_PRODUCTION_STAGE) { throw 'Choose a new production stage directory' }
if (!(Test-Path 'target/release-web/pkg/.l2-build-stamp' -PathType Leaf)) { throw 'Build Release first' }
$publishArgs = @('publish','production')
if ($L2Pack) { $publishArgs += '--l2pack' }
& .\.local\editor-tools\l2-build.exe @publishArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& .\.local\editor-tools\l2-build.exe stage $env:L2_RELEASE_PUBLIC_KEY $env:L2_PRODUCTION_STAGE --production
exit $LASTEXITCODE
