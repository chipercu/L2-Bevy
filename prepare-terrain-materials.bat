@echo off
cd /d "%~dp0"
node scripts/prepare-terrain-materials.mjs
if errorlevel 1 echo Preparation failed.
pause
