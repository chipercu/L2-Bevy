# Open a separate browser window, preserving the existing browser profile.
param([Parameter(Mandatory=$true)][string]$Url)
$browser = $env:L2_BROWSER_EXE
if (!$browser) {
    $choice = Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice' -ErrorAction SilentlyContinue
    if ($choice.ProgId) {
        $command = Get-Item -LiteralPath ("Registry::HKEY_CLASSES_ROOT\" + $choice.ProgId + "\shell\open\command") -ErrorAction SilentlyContinue
        if ($command) {
            $value = $command.GetValue('')
            if ($value -match '^\s*"([^"]+\.exe)"') { $browser = $Matches[1] }
            elseif ($value -match '^\s*([^"]+?\.exe)(?:\s|$)') { $browser = $Matches[1] }
        }
    }
}
if ($browser) {
    $browser = [Environment]::ExpandEnvironmentVariables($browser)
    $name = [IO.Path]::GetFileName($browser).ToLowerInvariant()
    $flag = switch ($name) {
        'firefox.exe' { '-new-window' }
        { $_ -in @('chrome.exe','msedge.exe','brave.exe','vivaldi.exe','opera.exe','launcher.exe','chromium.exe') } { '--new-window' }
        default { $null }
    }
    if ($flag -and (Test-Path -LiteralPath $browser -PathType Leaf)) {
        Start-Process -FilePath $browser -ArgumentList @($flag, ('"' + $Url + '"'))
        return
    }
}
Write-Warning 'Browser does not support a known new-window flag. Opening the default URL handler.'
Start-Process $Url
