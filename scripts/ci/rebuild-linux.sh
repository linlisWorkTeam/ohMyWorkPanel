#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
SOURCE_DATE_EPOCH="$(git show -s --format=%ct HEAD)"
export SOURCE_DATE_EPOCH
export TZ=UTC LC_ALL=C.UTF-8
artifacts="$PWD/output/artifacts"

# Cargo hashes compiler flags. Reuse the same path, with a fresh directory each time.
export CARGO_TARGET_DIR="$scratch/target"
export RUSTFLAGS="--remap-path-prefix=$scratch=/build --remap-path-prefix=$PWD=/build/src"
for pass in 1 2; do
  pnpm run build:web --emptyOutDir
  cargo build --locked --release --manifest-path src-tauri/Cargo.toml --no-default-features --bin ohmyworkpanel-server
  bash scripts/package-linux-server.sh
  (cd "$artifacts" && sha256sum --check SHA256SUMS)
  if [[ $pass == 2 ]]; then
    diff -u "$scratch/first" "$artifacts/SHA256SUMS"
  else
    cp "$artifacts/SHA256SUMS" "$scratch/first"
    mv "$CARGO_TARGET_DIR" "$scratch/previous"
  fi
done
cp "$scratch/first" "$artifacts/first-build.sha256"
tar -xzf "$artifacts/ohmyworkpanel-web-server-linux-x64.tar.gz" -C "$scratch"
tar -xzf "$artifacts/web-dist-linux-x64.tar.gz" -C "$scratch"
package="$scratch/ohMyWorkPanel-linux-x64"
diff -r "$scratch/dist" "$package/web"
cmp "$artifacts/manifest.json" "$package/manifest.json"
bash scripts/smoke-linux-server-package.sh "$package"
