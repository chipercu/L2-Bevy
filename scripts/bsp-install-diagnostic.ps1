param(
    [Parameter(Mandatory=$true)][string]$Package,
    [switch]$Install
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$Package = (Resolve-Path -LiteralPath $Package).Path
if (!(Test-Path -LiteralPath (Join-Path $Package 'DIAGNOSTIC_ONLY.txt') -PathType Leaf)) { throw 'Diagnostic marker missing' }
$lines = @(Get-Content -LiteralPath (Join-Path $Package 'index.bsi1'))
if ($lines.Count -lt 2 -or $lines[0] -cne 'BSI1' -or $lines.Count -gt 10001) { throw 'Invalid index' }
$expected = @{'index.bsi1'=$true;'DIAGNOSTIC_ONLY.txt'=$true;'surface-policy.txt'=$true}
$seen = @{}
foreach ($line in $lines | Select-Object -Skip 1) {
    $parts = $line.Trim() -split '\s+'
    if ($parts.Count -ne 8) { throw 'Invalid index row' }
    $x = [int]::Parse($parts[0], [Globalization.CultureInfo]::InvariantCulture)
    $z = [int]::Parse($parts[1], [Globalization.CultureInfo]::InvariantCulture)
    $id = "${x}_${z}"
    if ($seen.ContainsKey($id)) { throw "Duplicate cell $id" }
    $seen[$id] = $true
    $bounds = @(2..7 | ForEach-Object { [single]::Parse($parts[$_], [Globalization.CultureInfo]::InvariantCulture) })
    foreach ($v in $bounds) { if ([single]::IsNaN($v) -or [single]::IsInfinity($v)) { throw 'Nonfinite bounds' } }
    foreach ($i in 0..2) { if ($bounds[$i] -gt $bounds[$i+3]) { throw 'Reversed bounds' } }
    foreach ($ext in @('bsm1','bcol')) {
        $name = "$id.$ext"
        $expected[$name] = $true
        $file = Get-Item -LiteralPath (Join-Path $Package $name)
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -gt 64MB) { throw "Invalid file $name" }
        $bytes = [IO.File]::ReadAllBytes($file.FullName)
        if ($ext -eq 'bsm1') {
            if ($bytes.Length -lt 8 -or [Text.Encoding]::ASCII.GetString($bytes,0,4) -cne 'BSM1') { throw "Invalid BSM1 $name" }
        } else {
            if ($bytes.Length -lt 12 -or [Text.Encoding]::ASCII.GetString($bytes,0,8) -cne 'BSPCOL01') { throw "Invalid collision $name" }
            $count = [BitConverter]::ToUInt32($bytes,8)
            if ($count -gt 250000 -or $bytes.Length -ne (12L + 76L*$count)) { throw "Invalid collision length $name" }
        }
    }
}
foreach ($file in Get-ChildItem -LiteralPath $Package -Force) {
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or !$expected.ContainsKey($file.Name)) { throw "Unexpected package entry $($file.Name)" }
}
Write-Host "Validated $($seen.Count) cells (structural checks only)"
if (!$Install) { return }
$dst = Join-Path $root 'target/diagnostics/bsp/17_22/chunks'
$parent = Split-Path -Parent $dst
New-Item -ItemType Directory -Path $parent -Force | Out-Null
$token = [Guid]::NewGuid().ToString('N')
$stage = Join-Path $parent "chunks-stage-$token"
$backupDir = Join-Path $root '.local/backups/bsp'
New-Item -ItemType Directory -Path $backupDir -Force | Out-Null
$backup = Join-Path $backupDir "chunks-backup-$token"
New-Item -ItemType Directory -Path $stage | Out-Null
$moved = $false
try {
    foreach ($file in Get-ChildItem -LiteralPath $Package -File) {
        Copy-Item -LiteralPath $file.FullName -Destination $stage
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath (Join-Path $stage $file.Name)).Hash) { throw 'Copy verification failed' }
    }
    if (Test-Path -LiteralPath $dst) { Move-Item -LiteralPath $dst -Destination $backup; $moved = $true }
    Move-Item -LiteralPath $stage -Destination $dst
} catch {
    if ($moved -and !(Test-Path -LiteralPath $dst)) { Move-Item -LiteralPath $backup -Destination $dst }
    throw
}
Write-Host "Installed diagnostic chunks: $dst"
if ($moved) { Write-Host "Previous assets preserved: $backup" }
