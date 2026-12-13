@echo off
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\start-client.ps1" -Only
set "RESULT=%ERRORLEVEL%"
pause
exit /b %RESULT%
