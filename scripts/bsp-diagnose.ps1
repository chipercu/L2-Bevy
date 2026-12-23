param([Parameter(Mandatory=$true)][string]$Map,[Parameter(Mandatory=$true)][string]$Output)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$Map = (Resolve-Path -LiteralPath $Map).Path
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Output already exists; choose a new directory' }
$diagnostics = Join-Path $root '.local/editor-tools/l2-diagnostics.exe'
if (!(Test-Path -LiteralPath $diagnostics -PathType Leaf)) {
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'scripts/build-asset-index.ps1')
    if ($LASTEXITCODE) { throw 'Diagnostics build failed' }
}
& $diagnostics bsp-prepare $Map (Join-Path $root 'tools/l2-world-extractor/legacy/bsp-policy-17_22.experimental.json') $Output --experimental
if ($LASTEXITCODE -ne 0) { throw 'Preparation failed' }
$exe = Join-Path $Output 'bsp-diagnose.exe'
& rustc --edition=2024 (Join-Path $root 'tools/bsp-diagnose.rs') -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Diagnostic compilation failed' }
& $exe (Join-Path $Output 'geometry.bsp1') (Join-Path $Output 'repair.tsv')
if ($LASTEXITCODE -ne 0) { throw 'Diagnostic failed' }
