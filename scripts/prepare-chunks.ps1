$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    cargo run --locked -p l2-editor-tools --bin prepare-chunks
    if ($LASTEXITCODE -ne 0) { throw 'Chunk preparation failed' }
} finally {
    Pop-Location
}
