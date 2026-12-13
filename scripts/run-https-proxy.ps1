$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (!(Get-Command caddy -ErrorAction SilentlyContinue)) { throw 'Caddy 2 must be installed separately and available on PATH' }
if (Get-NetTCPConnection -LocalPort 8443 -State Listen -ErrorAction SilentlyContinue) { throw 'Port 8443 already occupied' }
if (!(Get-NetTCPConnection -LocalPort 8032 -State Listen -ErrorAction SilentlyContinue)) { throw 'Start Production first' }
& caddy run --config scripts/Caddyfile.local --adapter caddyfile
exit $LASTEXITCODE
