# Validate shared launchers without starting servers or publishing a release.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$expected = @{
    'L2 - Run Client'    = @('run-ide.ps1', '')
    'L2 - Test'          = @('test-client.ps1', '')
    'L2 - Run Release'   = @('run-ide.ps1', '-Release')
}
$files = @(Get-ChildItem -LiteralPath (Join-Path $root '.run') -Filter 'L2 - *.run.xml' -File)
if ($files.Count -ne $expected.Count) { throw 'Unexpected shared L2 configuration count' }
foreach ($file in $files) {
    [xml]$xml = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8
    $config = $xml.component.configuration
    $name = $config.name
    if ($config.type -ne 'ShConfigurationType' -or !$expected.ContainsKey($name) -or
        $file.Name -ne "$name.run.xml") { throw "Unexpected configuration in $file" }
    $script, $arguments = $expected[$name]
    $options = @{}
    foreach ($option in $config.option) { $options.Add($option.name, $option.value) }
    if ($options.EXECUTE_SCRIPT_FILE -ne 'true' -or
        $options.SCRIPT_WORKING_DIRECTORY -ne '$PROJECT_DIR$' -or
        $options.SCRIPT_PATH -ne ('$PROJECT_DIR$/scripts/' + $script) -or
        $options.SCRIPT_OPTIONS -ne $arguments -or
        $options.EXECUTE_IN_TERMINAL -ne 'false' -or
        $options.INTERPRETER_PATH -ne 'C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe' -or
        $options.INTERPRETER_OPTIONS -ne '-NoProfile -ExecutionPolicy Bypass -File') {
        throw "Unexpected command for $name"
    }
    $path = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot $script)).Path
    $errors = $null
    $null = [System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$null, [ref]$errors)
    if ($errors) { throw $errors[0] }
    Write-Output "$name -> $script $arguments"
}

# A nested worktree exposes its own shared launchers to the parent IDE project.
if ((Test-Path -LiteralPath (Join-Path $root '.git')) -and (Get-Command git -ErrorAction SilentlyContinue)) {
    $prefix = [IO.Path]::GetFullPath($root).TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar
    $trees = git -C $root -c core.quotepath=false worktree list --porcelain
    if ($LASTEXITCODE) { throw 'Cannot inspect Git worktrees for nested IDEA configurations' }
    foreach ($line in $trees) {
        if (!$line.StartsWith('worktree ')) { continue }
        $tree = [IO.Path]::GetFullPath($line.Substring(9))
        if (!$tree.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
        $launchers = Join-Path $tree '.run'
        if ((Test-Path -LiteralPath $launchers -PathType Container) -and
            (Get-ChildItem -LiteralPath $launchers -File -Filter 'L2 - *.run.xml')) {
            throw "Nested L2 launchers in $launchers. Move the worktree outside the project with git worktree move."
        }
    }
}
