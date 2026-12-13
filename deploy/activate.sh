#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "${1:-}" in
  release-*) ;;
  *) echo 'Usage: sh deploy/activate.sh release-NNNN' >&2; exit 2 ;;
esac
case "$1" in *[!a-zA-Z0-9-]*) exit 2;; esac
docker compose run --rm --no-deps backend scripts/activate-production.mjs /data/state /data/trust/public.der "/data/releases/$1"
