#!/usr/bin/env bash
set -euo pipefail
PACKAGE_DIR="${1:-output/packages/ohMyWorkPanel-linux-x64}"
BIN="$PACKAGE_DIR/bin/ohmyworkpanel-server"
WEB="$PACKAGE_DIR/web"
[[ -x "$BIN" ]] || { echo "server binary missing or not executable: $BIN" >&2; exit 1; }
[[ -s "$WEB/index.html" ]] || { echo "web index missing: $WEB/index.html" >&2; exit 1; }
TMP="$(mktemp -d)"
PORT="$(python3 - <<'PY'
import socket
s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()
PY
)"
SERVER_PID=""
cleanup() {
  if [[ -n "$SERVER_PID" ]]; then kill "$SERVER_PID" 2>/dev/null || true; wait "$SERVER_PID" 2>/dev/null || true; fi
  rm -rf "$TMP"
}
trap cleanup EXIT
umask 077
export OHMYWORKPANEL_ADMIN_PASSWORD_FILE="$TMP/admin-password"
python3 -c 'import secrets; print(secrets.token_urlsafe(32))' > "$OHMYWORKPANEL_ADMIN_PASSWORD_FILE"
start_server() {
  OHMYWORKPANEL_PORT="$PORT" OHMYWORKPANEL_DATA_DIR="$TMP/data" OHMYWORKPANEL_WEB_DIST="$WEB" "$BIN" >"$TMP/server.log" 2>&1 &
  SERVER_PID="$!"
  for _ in $(seq 1 30); do
    if curl --silent --fail "http://127.0.0.1:$PORT/api/health" -o "$TMP/health.json"; then
      return
    fi
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then break; fi
    sleep 1
  done
  cat "$TMP/server.log" >&2
  echo "server did not become healthy within 30 seconds" >&2
  return 1
}
verify_admin_login() {
  python3 - "$PORT" "$TMP/admin-password" <<'PYTHON'
import json, sys, urllib.error, urllib.request
from pathlib import Path

url = f"http://127.0.0.1:{sys.argv[1]}/api/auth/login"
def login(password):
    body = json.dumps({"username": "root", "password": password}).encode()
    request = urllib.request.Request(url, data=body, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=5) as response:
        assert json.load(response)["isAdmin"]

login(Path(sys.argv[2]).read_text().strip())
try:
    login("root")
except urllib.error.HTTPError as error:
    assert error.code == 401
else:
    raise SystemExit("Legacy default administrator password was accepted")
PYTHON
}

start_server
verify_admin_login
kill "$SERVER_PID"
wait "$SERVER_PID" || true
SERVER_PID=""
unset OHMYWORKPANEL_ADMIN_PASSWORD_FILE
start_server
verify_admin_login
grep -q '"ok"[[:space:]]*:[[:space:]]*true' "$TMP/health.json"
curl --silent --show-error --fail "http://127.0.0.1:$PORT/" -o "$TMP/index.html"
grep -q 'id="root"' "$TMP/index.html"
python3 - "$TMP/index.html" "$PORT" <<'PY'
import re, sys, urllib.request
html, port = sys.argv[1], sys.argv[2]
text = open(html, encoding="utf-8").read()
assets = re.findall(r'(?:src|href)="(/assets/[^"]+\.(?:js|css))"', text)
if not assets: raise SystemExit("index.html does not reference built JS/CSS assets")
for path in assets:
    with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}", timeout=5) as response:
        if response.status != 200: raise SystemExit(f"asset failed: {path} -> {response.status}")
print(f"HTTP smoke passed: {len(assets)} frontend assets served")
PY
echo "Linux Web + Server package smoke test passed"
