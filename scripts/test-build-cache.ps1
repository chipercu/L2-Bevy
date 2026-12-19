$ErrorActionPreference = 'Stop'
$parent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$fixture = Join-Path $parent ('l2-maintenance-' + [guid]::NewGuid().ToString('N'))
$old = [DateTime]::UtcNow.AddDays(-40)
function Assert-L2Fixture([string]$path, [bool]$present) {
    if ((Test-Path -LiteralPath $path) -ne $present) { throw "Unexpected cache state: $path" }
}
function New-L2Fixture([string]$name) {
    $file = Join-Path $fixture $name
    [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file)) | Out-Null
    [IO.File]::WriteAllText($file, 'fixture')
    [IO.File]::SetLastWriteTimeUtc($file,$old)
    return $file
}
[IO.Directory]::CreateDirectory($fixture) | Out-Null
try {
    $tool = Join-Path $fixture 'scripts\maintain-build-cache.ps1'
    [IO.Directory]::CreateDirectory((Split-Path $tool -Parent)) | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'maintain-build-cache.ps1') -Destination $tool
    $null = New-L2Fixture 'Cargo.toml'
    $tag = New-L2Fixture 'target\CACHEDIR.TAG'
    $lockFile = New-L2Fixture 'target\debug\.cargo-lock'
    $timing = New-L2Fixture 'target\cargo-timings\cargo-timing-20260101T123456Z-123abc.html'
    $library = New-L2Fixture 'target\debug\deps\libbevy.rlib'
    $private = New-L2Fixture 'target\bsp-v198-verified\source.bin'
    $retained = New-L2Fixture 'target\debug\incremental\custom-1111111111111\notes.bin'
    $inc = New-L2Fixture 'target\debug\incremental\demo-1234567890123\s-abc-123\dep-graph.bin'
    $meta = New-L2Fixture 'target\debug\incremental\demo-1234567890123\s-abc-123\metadata.rmeta'
    $wasmLock = New-L2Fixture 'target\wasm32-unknown-unknown\web-dev\.cargo-lock'
    $wasm = New-L2Fixture 'target\wasm32-unknown-unknown\web-dev\incremental\demo-3456789012345\s-abc-123\thin-lto-past-keys.bin'
    $recent = New-L2Fixture 'target\debug\incremental\demo-2222222222222\s-abc-123\work-products.bin'
    [IO.File]::SetLastWriteTimeUtc($recent,[DateTime]::UtcNow)
    foreach ($dir in (Get-ChildItem -LiteralPath (Join-Path $fixture 'target') -Directory -Recurse)) {
        $dir.LastWriteTimeUtc = $old
    }
    & $tool -Apply
    Assert-L2Fixture $timing $true
    [IO.File]::WriteAllText($tag,'Signature: 8a477f597d28d172789f06886806bc55')
    & $tool
    Assert-L2Fixture $inc $true
    Assert-L2Fixture $timing $true
    $handle = [IO.File]::Open($lockFile,'Open','ReadWrite','None')
    try { & $tool -Apply -Daily } finally { $handle.Dispose() }
    Assert-L2Fixture $inc $true
    Assert-L2Fixture $timing $false
    & $tool -Apply -Daily
    Assert-L2Fixture $inc $false
    Assert-L2Fixture $meta $false
    Assert-L2Fixture $wasm $false
    Assert-L2Fixture $wasmLock $true
    foreach ($path in $private,$library,$retained,$recent) { Assert-L2Fixture $path $true }
    $next = New-L2Fixture 'target\cargo-timings\cargo-timing-20260102T123456Z-123abc.html'
    & $tool -Apply -Daily
    Assert-L2Fixture $next $true
    Write-Host '[l2-bevy] Cache tests passed'
} finally {
    $full = (Resolve-Path -LiteralPath $fixture).Path
    if (($full -ne $fixture) -or ([IO.Path]::GetDirectoryName($full) -ne $parent.TrimEnd('\')) -or
        ([IO.Path]::GetFileName($full) -notmatch '^l2-maintenance-[0-9a-f]{32}$')) { throw 'Unexpected test path' }
    Remove-Item -LiteralPath $full -Force -Recurse
}
