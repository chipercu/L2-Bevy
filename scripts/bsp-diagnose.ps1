param([Parameter(Mandatory=$true)][string]$Map,[Parameter(Mandatory=$true)][string]$Output)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$Map = (Resolve-Path -LiteralPath $Map).Path
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Output already exists; choose a new directory' }
$legacy = Join-Path $root 'tools/l2-world-extractor/legacy'
& node (Join-Path $legacy 'bsp-prepare.mjs') $Map (Join-Path $legacy 'bsp-policy-17_22.experimental.json') $Output --experimental
if ($LASTEXITCODE -ne 0) { throw 'Preparation failed' }
$exe = Join-Path $Output 'bsp-diagnose.exe'
& rustc --edition=2024 (Join-Path $root 'tools/bsp-diagnose.rs') -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Diagnostic compilation failed' }
& $exe (Join-Path $Output 'geometry.bsp1') (Join-Path $Output 'repair.tsv')
if ($LASTEXITCODE -ne 0) { throw 'Diagnostic failed' }
