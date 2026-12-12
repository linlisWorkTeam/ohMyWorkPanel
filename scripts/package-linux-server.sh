#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(python3 -c 'import json; print(json.load(open("src-tauri/tauri.conf.json", encoding="utf-8"))["version"])')"
COMMIT="${BUILD_COMMIT:-$(git rev-parse HEAD 2>/dev/null || echo unknown)}"
BUILD_TYPE="${BUILD_TYPE:-local}"
export LC_ALL=C TZ=UTC
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git show -s --format=%ct HEAD)}"
[[ "$SOURCE_DATE_EPOCH" =~ ^[0-9]+$ ]] || { echo "invalid source timestamp" >&2; exit 1; }
SERVER="${CARGO_TARGET_DIR:-src-tauri/target}/release/ohmyworkpanel-server"
umask 022
PACKAGE_NAME="ohMyWorkPanel-linux-x64"
ARTIFACT_DIR="$ROOT/output/artifacts"
STAGE="$ROOT/output/packages/$PACKAGE_NAME"

[[ -f dist/index.html ]] || { echo "missing dist/index.html; run pnpm run build:web first" >&2; exit 1; }
[[ -x "$SERVER" ]] || { echo "missing Linux server binary; build it first" >&2; exit 1; }

rm -rf "$STAGE" "$ARTIFACT_DIR"
mkdir -p "$STAGE/bin" "$STAGE/web" "$STAGE/scripts" "$STAGE/config" "$ARTIFACT_DIR"
install -m 0755 "$SERVER" "$STAGE/bin/ohmyworkpanel-server"
cp -a dist/. "$STAGE/web/"
install -m 0755 packaging/linux/start.sh "$STAGE/scripts/start.sh"
install -m 0644 packaging/linux/.env.example "$STAGE/config/.env.example"
install -m 0644 README.md "$STAGE/README.md"
install -m 0644 LICENSE "$STAGE/LICENSE"
if [[ -f CHANGELOG.md ]]; then install -m 0644 CHANGELOG.md "$STAGE/CHANGELOG.md"; fi

python3 - "$STAGE/manifest.json" "$VERSION" "$COMMIT" "$BUILD_TYPE" <<'PY'
import json, os, platform, sys
from datetime import datetime, timezone
path, version, commit, build_type = sys.argv[1:]
manifest = {
    "project": "ohMyWorkPanel",
    "version": version,
    "commit": commit,
    "platform": "linux",
    "architecture": platform.machine(),
    "build_type": build_type,
    "built_at": datetime.fromtimestamp(int(os.environ["SOURCE_DATE_EPOCH"]), timezone.utc).isoformat(),
    "deliverables": ["bin/ohmyworkpanel-server", "web/"]
}
with open(path, "w", encoding="utf-8") as f:
    json.dump(manifest, f, ensure_ascii=False, indent=2)
    f.write("\n")
PY

archive() {
  tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
    --format=gnu --mode='u+rwX,go+rX,go-w' -cf - -C "$1" "$2" | gzip -n > "$ARTIFACT_DIR/$3"
}
archive "$ROOT/output/packages" "$PACKAGE_NAME" ohmyworkpanel-web-server-linux-x64.tar.gz
archive "$ROOT" dist web-dist-linux-x64.tar.gz
cp "$STAGE/manifest.json" "$ARTIFACT_DIR/manifest.json"
(cd "$ARTIFACT_DIR" && sha256sum web-dist-linux-x64.tar.gz ohmyworkpanel-web-server-linux-x64.tar.gz > SHA256SUMS)
echo "Packaged version $VERSION ($COMMIT)"
ls -lh "$ARTIFACT_DIR"
