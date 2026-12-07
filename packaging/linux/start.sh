#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export OHMYWORKPANEL_WEB_DIST="${OHMYWORKPANEL_WEB_DIST:-$ROOT/web}"
export OHMYWORKPANEL_PORT="${OHMYWORKPANEL_PORT:-8080}"
export OHMYWORKPANEL_DATA_DIR="${OHMYWORKPANEL_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/ohmyworkpanel}"
mkdir -p "$OHMYWORKPANEL_DATA_DIR"
exec "$ROOT/bin/ohmyworkpanel-server"
