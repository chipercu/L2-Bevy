@echo off
cd /d "%~dp0..\.."
powershell.exe -NoProfile -File scripts\build-asset-index.ps1
if errorlevel 1 exit /b 1
start "L2 World Extractor" ".local\editor-tools\l2-editor-server.exe" --extractor
timeout /t 2 /nobreak >nul
start "" http://127.0.0.1:8787
