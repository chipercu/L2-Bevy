@echo off
cd /d "%~dp0"
setlocal
set RUSTFLAGS=--cfg getrandom_backend="wasm_js"
cargo check --locked --profile web-dev --target wasm32-unknown-unknown --features webgpu
set "RESULT=%ERRORLEVEL%"
pause
exit /b %RESULT%
