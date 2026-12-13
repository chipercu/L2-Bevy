@echo off
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build-web.ps1" -Profile release
set "RESULT=%ERRORLEVEL%"
pause
exit /b %RESULT%
