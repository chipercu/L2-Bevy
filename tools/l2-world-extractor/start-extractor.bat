@echo off
cd /d "%~dp0"
where node >nul 2>nul || (echo Install Node.js 22 LTS & pause & exit /b 1)
start "L2 World Extractor" node server.mjs
timeout /t 2 /nobreak >nul
start "" http://127.0.0.1:8787
