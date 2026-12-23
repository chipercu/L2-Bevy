$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
& (Join-Path $PSScriptRoot 'build-asset-index.ps1') -IfMissing
if (!$?) { throw 'Native tools build failed' }
foreach ($name in @('L2_PRODUCTION_STATE','L2_RELEASE_PUBLIC_KEY','L2_PRODUCTION_STAGE')) {
    if (![Environment]::GetEnvironmentVariable($name)) { throw "Set $name locally before activation" }
}
& .\.local\editor-tools\l2-build.exe activate $env:L2_PRODUCTION_STATE $env:L2_RELEASE_PUBLIC_KEY $env:L2_PRODUCTION_STAGE
exit $LASTEXITCODE
