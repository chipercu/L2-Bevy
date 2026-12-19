$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $out = Join-Path (Get-Location).Path 'target/prepare-chunks'
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    $lib = Join-Path $out 'libl2_bevy.rlib'
    $exe = Join-Path $out 'prepare_chunks.exe'
    Write-Host '[l2-bevy] Compiling standalone terrain library'
    rustc --edition=2024 --crate-name l2_bevy --crate-type rlib -C opt-level=2 tools/terrain-export-lib.rs -o $lib
    if ($LASTEXITCODE -ne 0) { throw 'Terrain library compilation failed' }
    Write-Host '[l2-bevy] Compiling standalone exporter'
    rustc --edition=2024 -C opt-level=2 examples/prepare_chunks.rs --extern "l2_bevy=$lib" -L "dependency=$out" -o $exe
    if ($LASTEXITCODE -ne 0) { throw 'Exporter compilation failed' }
    & $exe
    if ($LASTEXITCODE -ne 0) { throw 'Chunk preparation failed' }
} finally {
    Pop-Location
}
