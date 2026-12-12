#!/usr/bin/env bash
# Test the actual archive script against synthetic inputs, never the developer's dist.
set -euo pipefail
cd "$(dirname "$0")/../.."
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture"/{scripts,src-tauri/target/release,dist}
cp scripts/package-linux-server.sh "$fixture/scripts/"
cp -R packaging "$fixture/"
cp README.md LICENSE "$fixture/"
cp src-tauri/tauri.conf.json "$fixture/src-tauri/"
cd "$fixture"
unset CARGO_TARGET_DIR
export BUILD_COMMIT=fixture BUILD_TYPE=test SOURCE_DATE_EPOCH=1700000000
if command -v cygpath >/dev/null 2>&1; then
  python3() { python "$@"; }
  export -f python3
fi
printf '#!/bin/sh\nexit 0\n' > src-tauri/target/release/ohmyworkpanel-server
chmod +x src-tauri/target/release/ohmyworkpanel-server
echo test > dist/index.html
bash scripts/package-linux-server.sh >/dev/null
cp output/artifacts/SHA256SUMS first
touch -t 202001010000 dist/index.html
bash scripts/package-linux-server.sh >/dev/null
cmp first output/artifacts/SHA256SUMS
cd output/artifacts
sha256sum --check SHA256SUMS
echo damaged >> web-dist-linux-x64.tar.gz
if sha256sum --check SHA256SUMS >/dev/null 2>&1; then
  echo 'Corrupted archive was accepted' >&2
  exit 1
fi
echo "Archive controls: OK"
