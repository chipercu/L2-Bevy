$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $out = 'target/dependency-audit'
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    cargo tree --locked --target wasm32-unknown-unknown --features webgpu -e features | Set-Content -Encoding UTF8 "$out/wasm-features.txt"
    if ($LASTEXITCODE -ne 0) { throw 'Cargo feature audit failed' }
    cargo tree --locked --target wasm32-unknown-unknown --features webgpu -e normal --prefix none --format '{p}' | Sort-Object -Unique | Set-Content -Encoding UTF8 "$out/wasm-packages.txt"
    if ($LASTEXITCODE -ne 0) { throw 'Cargo package audit failed' }
    cargo tree --locked --target wasm32-unknown-unknown --features webgpu --duplicates | Set-Content -Encoding UTF8 "$out/wasm-duplicates.txt"
    if ($LASTEXITCODE -ne 0) { throw 'Cargo duplicate audit failed' }
    cargo tree --locked --features webgpu -e features | Set-Content -Encoding UTF8 "$out/native-features.txt"
    if ($LASTEXITCODE -ne 0) { throw 'Native feature audit failed' }
    Write-Host "Reports: $out"
} finally { Pop-Location }
