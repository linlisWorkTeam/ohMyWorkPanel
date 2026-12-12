#!/usr/bin/env bash
# Mandatory quality gate before canary deploy. Fail-closed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT}"

export TZ=UTC LC_ALL=C.UTF-8
# A temp directory within a checkout must not inherit the parent repository.
if command -v cygpath >/dev/null 2>&1; then
  mkdir -p "$ROOT/.cache"
  gate_temp="$(mktemp -d "$ROOT/.cache/gate-XXXXXXXX")"
else
  gate_temp="$(mktemp -d)"
fi
trap 'rm -rf "$gate_temp"' EXIT
export TMPDIR="$gate_temp"
if command -v cygpath >/dev/null 2>&1; then
  export TEMP="$(cygpath -am "$gate_temp")"
  export TMP="$TEMP" GIT_CEILING_DIRECTORIES="$TEMP"
else
  export GIT_CEILING_DIRECTORIES="$gate_temp"
fi
# Match run-isolation.sh. Avoid generating full debug symbols within the
# Rust subprocess memory budget. Test assertions and release builds are unchanged.
export CARGO_PROFILE_TEST_DEBUG="${CARGO_PROFILE_TEST_DEBUG:-0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-1}"
# Keep Node heap modest on 2GB hosts. Never ulimit -v the whole script (Vitest Wasm needs headroom).
export NODE_OPTIONS="${NODE_OPTIONS:---max-old-space-size=768}"

mkdir -p output/ci
rm -f output/ci/{rust.log,vitest.json,suite.json}
echo "==> test-gate: AI contribution harness"
bash "${ROOT}/scripts/ai-harness.test.sh"

echo "==> test-gate: archive reproducibility"
bash scripts/ci/archive.test.sh

echo "==> test-gate: frontend color purity"
pnpm run check:colors

echo "==> test-gate: frontend lint"
pnpm run lint

echo "==> test-gate: frontend production build"
pnpm run build

echo "==> test-gate: web production build"
pnpm run build:web

echo "==> test-gate: frontend (vitest)"
pnpm exec vitest run --pool=forks --maxWorkers=1 --reporter=default --reporter=json --outputFile.json=output/ci/vitest.json

echo "==> test-gate: rust format"
cargo fmt --manifest-path "${ROOT}/src-tauri/Cargo.toml" --all -- --check

echo "==> test-gate: rust clippy"
cargo clippy --locked --manifest-path "${ROOT}/src-tauri/Cargo.toml" --all-targets --all-features -- -D warnings

echo "==> test-gate: rust lib (no gui features)"
# Isolate ulimit so it cannot affect this shell after cargo exits.
bash -c '
  set -euo pipefail
  cd "$1/src-tauri"
  ulimit -v 1800000 2>/dev/null || true
  cargo test --locked --no-default-features --lib -- --color never
' bash "${ROOT}" | tee output/ci/rust.log
pnpm exec node scripts/ci/evidence.mjs

echo "==> test-gate: extension host purity"
bash "${ROOT}/scripts/check-extension-purity.sh"

echo "==> test-gate: OK"
