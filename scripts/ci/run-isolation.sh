#!/usr/bin/env bash
# One process per ignored test. A filter matching zero tests exits successfully in libtest.
set -euo pipefail
cd "$(dirname "$0")/../.."
# Reuse the exact test profile from the mandatory project gate.
export CARGO_PROFILE_TEST_DEBUG="${CARGO_PROFILE_TEST_DEBUG:-0}"
bin="$(cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --lib --no-run --message-format=json |
  jq -ser '[.[] | select(.profile.test == true and .executable != null) | .executable] | if length == 1 then .[0] else error("expected one library test executable") end')"
mkdir -p output/ci
export RUNNER_SMOKE_PARENT_ONLY=present
for name in \
  agents::adapters::runner::tests::runner_mounts_only_selected_workspace_and_runs_non_root \
  web::acl_tests::web_workspace_file_boundaries \
  agents::adapters::runner::tests::root_runner_drops_identity_and_is_offline_by_default
do
  args=()
  if [[ "$name" == *::root_runner_* ]]; then args=(sudo --); fi
  bash scripts/ci/exact-test.sh "$bin" "$name" "${args[@]}" | tee "output/ci/${name##*::}.log"
done
