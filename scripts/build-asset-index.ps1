param([switch]$Test)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$dir = '.local/editor-tools'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
if ($Test) {
    rustc --edition=2024 --test tools/asset-index.rs -o "$dir/asset-index-test.exe"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    & "$dir/asset-index-test.exe"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
# Never let link.exe truncate the live worker during a long import.
$directory = (Resolve-Path -LiteralPath $dir).Path
$worker = Join-Path $directory 'asset-index.exe'
$stage = Join-Path $directory ('index-' + [guid]::NewGuid().ToString('N') + '.exe')
try {
    rustc --edition=2024 tools/asset-index.rs -o $stage
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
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
exit 0
