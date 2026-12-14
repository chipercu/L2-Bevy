param([Parameter(Mandatory=$true)][string]$Bundle,[Parameter(Mandatory=$true)][string]$Output,[int[]]$SurfaceRef=@())
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$Bundle = (Resolve-Path -LiteralPath $Bundle).Path
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Output already exists' }
New-Item -ItemType Directory -Path $Output | Out-Null
$legacy = Join-Path $root 'tools/l2-world-extractor/legacy'
$geometry = Join-Path $Bundle 'geometry.bsp1'
$report = Join-Path $Bundle 'editable.json'
$review = Join-Path $Output 'roles.candidate.json'
$roles = Join-Path $Output 'roles.bin'
$overrideArgs = @($SurfaceRef | ForEach-Object { "--surface=$_" })
& node (Join-Path $legacy 'bsp-role-candidate.mjs') $report $geometry $review --experimental @overrideArgs
if ($LASTEXITCODE -ne 0) { throw 'Role candidate failed' }
& node (Join-Path $legacy 'bsp-roles.mjs') $report $geometry $review $roles
if ($LASTEXITCODE -ne 0) { throw 'Role encoding failed' }
$exe = Join-Path $Output 'bsp-compile-mixed.exe'
& rustc --edition=2024 (Join-Path $root 'tools/bsp-compile-mixed.rs') -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Compiler build failed' }
& $exe $geometry (Join-Path $Bundle 'reviewed.bse1') (Join-Path $Bundle 'operations.bin') $roles (Join-Path $Output 'meshes') --experimental --repair-source
if ($LASTEXITCODE -ne 0) { throw 'Experimental CSG failed; retain console output' }
