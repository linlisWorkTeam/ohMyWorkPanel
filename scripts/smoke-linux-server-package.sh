#!/usr/bin/env bash
set -euo pipefail
PACKAGE_DIR="${1:-output/packages/ohMyWorkPanel-linux-x64}"
BIN="$PACKAGE_DIR/bin/ohmyworkpanel-server"
WEB="$PACKAGE_DIR/web"
[[ -x "$BIN" && -s "$WEB/index.html" ]] || { echo "missing server or index" >&2; exit 1; }
node "$(dirname "$0")/ci/web-smoke.mjs" "$BIN" "$WEB"
node "$(dirname "$0")/ci/cloud-startup.mjs" "$BIN" "$WEB"
node "$(dirname "$0")/ci/invite-startup.mjs" "$BIN" "$WEB"
