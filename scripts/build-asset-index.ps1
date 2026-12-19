param([switch]$Test)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$dir = 'target/editor-tools'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
if ($Test) {
    rustc --edition=2024 --test tools/asset-index.rs -o "$dir/asset-index-test.exe"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    & "$dir/asset-index-test.exe"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
rustc --edition=2024 tools/asset-index.rs -o "$dir/asset-index.exe"
exit $LASTEXITCODE
