@echo off
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-asset-index.ps1
if errorlevel 1 exit /b 1
.local\editor-tools\asset-index.exe --build-terrain %*
if errorlevel 1 echo Preparation failed.
pause
