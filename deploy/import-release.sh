#!/bin/sh
# Run as the trusted Linux release operator, never inside the backend.
set -eu
cd "$(dirname "$0")"
: "${L2_DATA_DIR:?Set absolute L2_DATA_DIR}"
case "$L2_DATA_DIR" in /*) ;; *) exit 2;; esac
name=${1:-}
case "$name" in release-*) ;; *) echo 'Usage: sh deploy/import-release.sh release-NNNN' >&2; exit 2;; esac
case "$name" in *[!a-zA-Z0-9-]*) exit 2;; esac
src="$L2_DATA_DIR/incoming/$name"
dst="$L2_DATA_DIR/releases/$name"
lock="$L2_DATA_DIR/releases/.import-lock"
mkdir "$lock"
tmp=''
cleanup() { if [ -n "$tmp" ]; then rm -rf -- "$tmp"; fi; rmdir "$lock"; }
trap cleanup EXIT
test -d "$src" && test ! -L "$src"
test ! -e "$dst" && test ! -L "$dst"
# Reject links and special files before copying. Incoming must be operator-controlled.
if [ -n "$(find "$src" ! -type d ! -type f -print -quit)" ]; then echo 'Unsupported incoming file type' >&2; exit 1; fi
tmp=$(mktemp -d "$L2_DATA_DIR/releases/.import.XXXXXXXX")
cp -R -- "$src/." "$tmp/"
chmod -R a+rX,go-w "$tmp"
docker compose run --rm --no-deps backend -e 'const fs=require("node:fs/promises"); import("./scripts/verify-production-stage.mjs").then(async m=>{await m.verifyProductionStage(process.argv[1],await fs.readFile("/data/trust/public.der"))}).catch(e=>{console.error(e.message);process.exit(1)})' "/data/releases/${tmp##*/}"
# GNU mv refuses replacing an existing target; verify that the move happened.
mv -T --no-clobber -- "$tmp" "$dst"
test ! -e "$tmp"
tmp=''
echo "Imported $name; activate separately with deploy/activate.sh"
