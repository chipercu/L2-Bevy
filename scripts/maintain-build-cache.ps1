# No arguments = preview. Only remove regenerable cache entries in this checkout.
[CmdletBinding()]
param([switch]$Apply, [switch]$Daily)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'target'
$cutoff = [DateTime]::UtcNow.AddDays(-30)
$stamp = Join-Path $target '.l2-maintenance'
$removed = 0
$bytes = 0L

function Test-L2CachePath([string]$Path) {
    $full = [IO.Path]::GetFullPath($Path)
    if (!$full.StartsWith($target + '\', [StringComparison]::OrdinalIgnoreCase)) { return $false }
    while ($full -ne $root) {
        $item = Get-Item -LiteralPath $full -Force -ErrorAction SilentlyContinue
        if (!$item -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $false }
        $full = [IO.Path]::GetDirectoryName($full)
    }
    return $true
}

# A Rust incremental compilation directory belongs to one crate. Keep the
# whole entry if even one child is recent, a link, or an unexpected file.
function Measure-L2Incremental([IO.DirectoryInfo]$Directory) {
    $size = 0L
    foreach ($child in $Directory.EnumerateFileSystemInfos()) {
        if (($child.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $child.LastWriteTimeUtc -ge $cutoff) { return -1L }
        if ($child -is [IO.DirectoryInfo]) {
            if ($child.Name -notmatch '^s-[a-z0-9-]+$') { return -1L }
            $sub = Measure-L2Incremental $child
            if ($sub -lt 0) { return -1L }
            $size += $sub
        } else {
            if ($child.Name -notmatch '^(s-[a-z0-9-]+\.lock|metadata\.rmeta|(dep-graph|query-cache|work-products|thin-lto-past-keys)\.bin|[a-z0-9]{25}\.(o|pre-lto\.bc))$') { return -1L }
            $size += $child.Length
        }
    }
    return $size
}

$tag = Join-Path $target 'CACHEDIR.TAG'
if (!(Test-Path -LiteralPath (Join-Path $root 'Cargo.toml') -PathType Leaf) -or
    !(Test-L2CachePath $tag) -or
    (Get-Content -LiteralPath $tag -TotalCount 1) -ne 'Signature: 8a477f597d28d172789f06886806bc55') { return }
if ($Daily -and (Test-L2CachePath $stamp) -and
    (Get-Item -LiteralPath $stamp -Force).LastWriteTimeUtc -gt [DateTime]::UtcNow.AddDays(-1)) { return }

$complete = $true
foreach ($name in 'debug','web-dev','release','wasm32-unknown-unknown\debug','wasm32-unknown-unknown\web-dev','wasm32-unknown-unknown\release','cargo-timings') {
    $folder = Join-Path $target $name
    if (!(Test-L2CachePath $folder)) { continue }
    $lock = $null
    try {
        $timings = $name -eq 'cargo-timings'
        if (!$timings) {
            # Skip a profile in use. Never clean dependencies or build scripts.
            $lockPath = Join-Path $folder '.cargo-lock'
            if (!(Test-L2CachePath $lockPath)) { continue }
            $lock = [IO.File]::Open($lockPath, 'Open', 'ReadWrite', 'None')
            $folder = Join-Path $folder 'incremental'
            if (!(Test-L2CachePath $folder)) { continue }
        }
        foreach ($item in (Get-ChildItem -LiteralPath $folder -Force)) {
            if ($item.LastWriteTimeUtc -ge $cutoff -or !(Test-L2CachePath $item.FullName)) { continue }
            if ($timings) {
                if ($item.PSIsContainer -or $item.Name -notmatch '^cargo-timing-[0-9]+T[0-9]+Z-[0-9a-f]+\.html$') { continue }
                $length = $item.Length
            } else {
                if (!$item.PSIsContainer -or $item.Name -notmatch '^[A-Za-z0-9_]+-[a-z0-9]{13}$') { continue }
                $length = Measure-L2Incremental $item
                if ($length -lt 0) { continue }
            }
            if ($Apply) {
                Remove-Item -LiteralPath $item.FullName -Recurse -Force
            } else {
                Write-Host "[preview] $($item.FullName)"
            }
            $bytes += $length
            $removed++
        }
    } catch [IO.IOException] {
        $complete = $false
        Write-Verbose "Cache busy: $name"
    } finally {
        if ($lock) { $lock.Dispose() }
    }
}
if ($Apply -and $Daily -and $complete) {
    if (!(Test-Path -LiteralPath $stamp)) {
        $marker = [IO.File]::Open($stamp, 'CreateNew', 'Write', 'None')
        $marker.Dispose()
    } elseif ((Test-L2CachePath $stamp) -and (Test-Path -LiteralPath $stamp -PathType Leaf)) {
        [IO.File]::SetLastWriteTimeUtc($stamp,[DateTime]::UtcNow)
    }
}
if ($removed -or !$Daily) {
    $action = if ($Apply) { 'removed' } else { 'would remove' }
    Write-Host ("[l2-bevy] Cache {0} {1} entries ({2:N1} MiB logical)" -f $action,$removed,($bytes / 1MB))
}
