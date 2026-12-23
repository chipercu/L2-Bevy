param([Parameter(Mandatory=$true)][string]$Bundle,[Parameter(Mandatory=$true)][string]$Output,[int[]]$SurfaceRef=@(),[string]$Resume='',[string]$ReviewedCap='',[ValidateRange(1,100000000)][int]$Budget=10000000,[switch]$VisualPreview,[string]$SurfacePolicy='',[string]$HistoryProbes='')
$ErrorActionPreference = 'Stop'
if ($Budget -ne 10000000 -and !$ReviewedCap) { throw 'Custom budget currently requires ReviewedCap (no checkpoints)' }
if ($ReviewedCap -and $Resume) { throw 'Reviewed cap cannot use Resume' }
if ($HistoryProbes -and !$ReviewedCap) { throw 'History probes require ReviewedCap' }
if ($ReviewedCap) { $ReviewedCap = (Resolve-Path -LiteralPath $ReviewedCap).Path }
if ($SurfacePolicy -and !$VisualPreview) { throw 'SurfacePolicy requires VisualPreview' }
if ($SurfacePolicy) { $SurfacePolicy = (Resolve-Path -LiteralPath $SurfacePolicy).Path }
$root = Split-Path -Parent $PSScriptRoot
$Bundle = (Resolve-Path -LiteralPath $Bundle).Path
# SSH sessions can start the process on another drive before Set-Location.
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Output already exists' }
New-Item -ItemType Directory -Path $Output | Out-Null
$diagnostics = Join-Path $root '.local/editor-tools/l2-diagnostics.exe'
if (!(Test-Path -LiteralPath $diagnostics -PathType Leaf)) {
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'scripts/build-asset-index.ps1')
    if ($LASTEXITCODE) { throw 'Diagnostics build failed' }
}
$geometry = Join-Path $Bundle 'geometry.bsp1'
$report = Join-Path $Bundle 'editable.json'
$review = Join-Path $Output 'roles.candidate.json'
$roles = Join-Path $Output 'roles.bin'
$overrideArgs = @($SurfaceRef | ForEach-Object { "--surface=$_" })
& $diagnostics bsp-role-candidate $report $geometry $review --experimental @overrideArgs
if ($LASTEXITCODE -ne 0) { throw 'Role candidate failed' }
& $diagnostics bsp-roles $report $geometry $review $roles
if ($LASTEXITCODE -ne 0) { throw 'Role encoding failed' }
$exe = Join-Path $Output 'bsp-compile-mixed.exe'
& rustc -O --edition=2024 (Join-Path $root 'tools/bsp-compile-mixed.rs') -o $exe
if ($LASTEXITCODE -ne 0) { throw 'Compiler build failed' }
$inputs = @($geometry,(Join-Path $Bundle 'reviewed.bse1'),(Join-Path $Bundle 'operations.bin'),$roles)
$sourceFiles = @(Get-ChildItem -LiteralPath (Join-Path $root 'src/bsp') -Recurse -File -Filter '*.rs' | Sort-Object FullName)
$hashes = @($inputs | ForEach-Object { (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash })
$hashes += @($sourceFiles | ForEach-Object { (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash })
$hashes += (Get-FileHash -LiteralPath (Join-Path $root 'tools/bsp-compile-mixed.rs') -Algorithm SHA256).Hash
$hashes += (& rustc -vV)
if ($LASTEXITCODE -ne 0) { throw 'Compiler identity failed' }
$hashes += 'BSC1:optimized:10000000:50000000:repair-source'
$sha = [Security.Cryptography.SHA256]::Create()
try { $identity = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes(($hashes -join "`n")))).Replace('-','').ToLowerInvariant() } finally { $sha.Dispose() }
$checkpointArgs = @('--checkpoint',$identity,(Join-Path $Output 'checkpoints'))
if ($Resume) { $checkpointArgs += (Resolve-Path -LiteralPath $Resume).Path }
if ($ReviewedCap) {
    $capCopy = Join-Path $Output 'reviewed-cap.txt'
    Copy-Item -LiteralPath $ReviewedCap -Destination $capCopy
    $checkpointArgs = @('--reviewed-cap',$capCopy)
}
$oldBudget = $env:L2_BSP_DIAGNOSTIC_BUDGET
$oldPreview = $env:L2_BSP_PREVIEW_DIRECTORY
$oldPolicy = $env:L2_BSP_SURFACE_POLICY
$oldHistory = $env:L2_BSP_HISTORY_PROBES
try {
$env:L2_BSP_HISTORY_PROBES = $null
if ($HistoryProbes) {
    $request = Join-Path $Output 'history.txt'
    Copy-Item -LiteralPath $HistoryProbes -Destination $request
    $env:L2_BSP_HISTORY_PROBES = $request
}
$env:L2_BSP_DIAGNOSTIC_BUDGET = [string]$Budget
$env:L2_BSP_SURFACE_POLICY = if ($SurfacePolicy) { $SurfacePolicy } else { $null }
$env:L2_BSP_PREVIEW_DIRECTORY = if ($VisualPreview) { Join-Path $Output "visual-preview" } else { $null }
$log = Join-Path $Output 'compile.log'
$oldErrorAction = $ErrorActionPreference
try {
    $ErrorActionPreference = 'Continue'
    & $exe $geometry (Join-Path $Bundle 'reviewed.bse1') (Join-Path $Bundle 'operations.bin') $roles (Join-Path $Output 'meshes') --experimental --repair-source @checkpointArgs 2>&1 | ForEach-Object { $_.ToString() } | Tee-Object -FilePath $log
    $compileExit = $LASTEXITCODE
} finally { $ErrorActionPreference = $oldErrorAction }
if ($compileExit -ne 0) { throw "Experimental CSG failed (exit $compileExit); see $log" }
} finally { $env:L2_BSP_DIAGNOSTIC_BUDGET = $oldBudget; $env:L2_BSP_PREVIEW_DIRECTORY = $oldPreview; $env:L2_BSP_SURFACE_POLICY = $oldPolicy; $env:L2_BSP_HISTORY_PROBES = $oldHistory }
