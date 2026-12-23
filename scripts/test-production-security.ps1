# Run only synthetic security fixtures; never publish or activate real releases.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$previousRustc = $env:RUSTC
try {
    if (!$previousRustc) {
        $env:RUSTC = (Get-Command rustc.exe -CommandType Application | Select-Object -First 1).Source
    }
    cargo test --locked -p l2-build --bin l2-build distribution::server
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo test --locked -p l2-build --test distribution production::
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally {
    $env:RUSTC = $previousRustc
}
