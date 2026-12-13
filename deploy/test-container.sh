#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export L2_DATA_DIR="$(mktemp -d)"
export L2_DOMAIN=localhost
export COMPOSE_PROJECT_NAME="l2-ci-$(basename "$L2_DATA_DIR" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9')"
# Docker assigns free loopback ports; production defaults remain 80/443.
export L2_HTTP_BIND=127.0.0.1:0
export L2_HTTPS_BIND=127.0.0.1:0
cleanup() {
  docker compose -f deploy/compose.yaml logs backend || true
  docker compose -f deploy/compose.yaml down -v || true
  sudo rm -rf "$L2_DATA_DIR"
}
trap cleanup EXIT
node scripts/create-docker-fixture.mjs "$L2_DATA_DIR"
chmod 755 "$L2_DATA_DIR"
chmod 755 "$L2_DATA_DIR/state"
sudo chown 1000:1000 "$L2_DATA_DIR/state"
mkdir "$L2_DATA_DIR/incoming"
mv "$L2_DATA_DIR/releases/release-0002" "$L2_DATA_DIR/incoming/"
cp -R "$L2_DATA_DIR/incoming/release-0002" "$L2_DATA_DIR/incoming/release-corrupt"
printf 'corrupt' > "$L2_DATA_DIR/incoming/release-corrupt/index.html"
if sh deploy/import-release.sh release-corrupt; then echo 'Corrupt import accepted' >&2; exit 1; fi
test ! -e "$L2_DATA_DIR/releases/release-corrupt"
cp -R "$L2_DATA_DIR/incoming/release-0002" "$L2_DATA_DIR/incoming/release-link"
ln -s /etc/passwd "$L2_DATA_DIR/incoming/release-link/extra"
if sh deploy/import-release.sh release-link; then echo 'Symlink import accepted' >&2; exit 1; fi
test ! -e "$L2_DATA_DIR/releases/release-link"
sh deploy/import-release.sh release-0002
if sh deploy/import-release.sh release-0002; then echo 'Duplicate import accepted' >&2; exit 1; fi
sh deploy/activate.sh release-0001
docker compose -f deploy/compose.yaml up -d --no-deps backend
dc() { docker compose -f deploy/compose.yaml "$@"; }
wait_sequence() {
  for i in $(seq 1 60); do
    if dc exec -T backend node -e "fetch('http://127.0.0.1:8032/',{method:'HEAD'}).then(r=>{if(!r.ok||r.headers.get('x-l2-release-sequence')!==process.argv[1])process.exit(1)}).catch(()=>process.exit(1))" "$1"; then return 0; fi
    sleep 1
  done
  return 1
}
wait_sequence 1
dc up -d --no-deps proxy
https_port=$(dc port proxy 443 | sed 's/.*://')
case "$https_port" in ''|*[!0-9]*) echo 'Invalid HTTPS port' >&2; exit 1;; esac
https_base="https://localhost:$https_port"
for i in $(seq 1 60); do
  if curl -ksS --fail -I "$https_base/" > "$L2_DATA_DIR/headers"; then break; fi
  sleep 1
done
grep -qi '^x-l2-release-sequence: 1' "$L2_DATA_DIR/headers"
grep -qi '^content-security-policy:.*script-src-attr' "$L2_DATA_DIR/headers"
grep -qi '^cross-origin-opener-policy: same-origin' "$L2_DATA_DIR/headers"
grep -qi '^cross-origin-embedder-policy: require-corp' "$L2_DATA_DIR/headers"
pack_hash=$(cat "$L2_DATA_DIR/pack-hash")
pack_url="$https_base/assets/distribution/packs/$pack_hash.l2pack"
check_pack() {
  curl -ksS --fail "$pack_url" -o "$L2_DATA_DIR/pack-download"
  test "$(sha256sum "$L2_DATA_DIR/pack-download" | cut -d ' ' -f 1)" = "$pack_hash"
  curl -ksS --fail -I "$pack_url" > "$L2_DATA_DIR/pack-headers"
  grep -qi '^content-type: application/octet-stream' "$L2_DATA_DIR/pack-headers"
  grep -qi '^x-l2-release-sequence: 1' "$L2_DATA_DIR/pack-headers"
  test "$(curl -ksS -o /dev/null -w '%{http_code}' "$https_base/assets/distribution/packs/$(printf '%064d' 0).l2pack")" = 404
}
check_pack
# Verify gateway errors through the actual HTTPS reverse proxy.
check_error() {
  expected="$1"
  shift
  test "$(curl -ksS -D "$L2_DATA_DIR/error-headers" -o /dev/null -w '%{http_code}' "$@")" = "$expected"
  grep -qi '^cache-control: no-store' "$L2_DATA_DIR/error-headers"
}
check_error 404 "$https_base/assets/distribution/manifest.json"
check_error 409 -H 'X-L2-Expected-Sequence: 2' "$https_base/"
check_error 400 -H 'X-L2-Expected-Sequence: invalid' "$https_base/"
check_error 405 -X POST "$https_base/"
grep -qi '^allow: GET, HEAD' "$L2_DATA_DIR/error-headers"
# Range is deliberately ignored until partial delivery is implemented.
test "$(curl -ksS -H 'Range: bytes=0-7' -o "$L2_DATA_DIR/range-download" -w '%{http_code}' "$pack_url")" = 200
test "$(sha256sum "$L2_DATA_DIR/range-download" | cut -d ' ' -f 1)" = "$pack_hash"
curl -ksS --fail "$https_base/client/1/l2pack-fetch.mjs" > /dev/null
id=$(dc ps -q backend)
dc exec -T backend node -e "const f=require('node:fs');if(process.getuid()===0)throw Error('root');for(const p of ['/app/probe','/data/releases/probe','/data/trust/public.der']){try{f.writeFileSync(p,'probe');throw Error('write allowed '+p)}catch(e){if(!['EROFS','EACCES','EPERM'].includes(e.code))throw e}}f.writeFileSync('/data/state/probe','ok');f.unlinkSync('/data/state/probe')"
test -z "$(docker port "$id")"
sh deploy/activate.sh release-0002
wait_sequence 2
check_pack
curl -ksS --fail "$https_base/client/1/l2pack-fetch.mjs" > /dev/null
test "$id" = "$(dc ps -q backend)"
dc restart backend
wait_sequence 2
check_pack
if sh deploy/activate.sh release-0001; then echo 'Rollback accepted' >&2; exit 1; fi
