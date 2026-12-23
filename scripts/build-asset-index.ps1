param([switch]$Test, [switch]$IfMissing)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$dir = '.local/editor-tools'
$tools = @('asset-index','prepare-chunks','l2-diagnostics','l2-editor-server','l2-build')
if ($IfMissing -and !$Test -and !($tools | Where-Object { !(Test-Path -LiteralPath "$dir/$_.exe" -PathType Leaf) })) { return }
# Keep the native compiler path consistent with IDEA without leaking it to WASM.
$previousRustc = $env:RUSTC
try {
    if (!$previousRustc) {
        $env:RUSTC = (Get-Command rustc.exe -CommandType Application | Select-Object -First 1).Source
    }
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    if ($Test) {
        cargo test --locked -p l2-mesh -p l2-assets -p l2-export -p l2-textures -p l2-materials -p l2-ue2 -p l2-world -p l2-editor-tools -p l2-editor-server -p l2-build
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
    # Never let link.exe truncate the live worker during a long import.
    $directory = (Resolve-Path -LiteralPath $dir).Path
    foreach ($name in $tools) {
        $package = if ($name -in @('asset-index','prepare-chunks','l2-diagnostics')) { 'l2-editor-tools' } else { $name }
        $worker = Join-Path $directory ($name + '.exe')
        $stage = Join-Path $directory ('index-' + [guid]::NewGuid().ToString('N') + '.exe')
        try {
            $messages = cargo build --locked -p $package --bin $name --message-format=json-render-diagnostics
            if ($LASTEXITCODE) { exit $LASTEXITCODE }
            $binary = $messages | ForEach-Object { ConvertFrom-Json -InputObject $_ } |
                Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq $name -and $_.executable }
            if (!$binary) { throw "Cargo did not report the $name executable" }
            [System.IO.File]::Copy($binary.executable, $stage)
            for ($attempt = 0; ; $attempt++) {
                try {
                    if ([System.IO.File]::Exists($worker)) {
                        [System.IO.File]::Replace($stage, $worker, [System.Management.Automation.Language.NullString]::Value)
                    } else {
                        [System.IO.File]::Move($stage, $worker)
                    }
                    break
                } catch {
                    if ($attempt -ge 100) { throw }
                    Start-Sleep -Milliseconds 200
                }
            }
        } finally {
            foreach ($file in @($stage, [System.IO.Path]::ChangeExtension($stage, '.pdb'))) {
                if ([System.IO.File]::Exists($file)) { Remove-Item -LiteralPath $file -Force }
            }
        }
    }
} finally {
    $env:RUSTC = $previousRustc
}
exit 0
