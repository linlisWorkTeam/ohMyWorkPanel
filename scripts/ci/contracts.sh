#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
reject() {
  if "$@" >"$fixture/failure.log" 2>&1; then
    echo "unexpected success: $*" >&2
    exit 1
  fi
}

# Exercise the actual harness in a throwaway repository with committed changes.
(
  cd "$fixture"
  unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE AI_HARNESS_BASE_REF
  git init -q
  git config core.autocrlf false
  mkdir -p scripts/lib src/chat src-tauri/src
  cp "$root/scripts/ai-harness.sh" scripts/
  touch README.md
  git add .
  git -c user.email=ci@example.invalid -c user.name=CI -c commit.gpgsign=false commit -qm base
  PR_BASE_SHA="$(git rev-parse HEAD)"
  export PR_BASE_SHA PUSH_BEFORE="$PR_BASE_SHA"
  for event in push pull_request; do
    [[ "$(GITHUB_EVENT_NAME=$event bash "$root/scripts/ci/base.sh")" == "$PR_BASE_SHA" ]]
  done
  reject env GITHUB_EVENT_NAME=push PUSH_BEFORE=incorrect bash "$root/scripts/ci/base.sh"
  [[ "$(GITHUB_EVENT_NAME=workflow_dispatch bash "$root/scripts/ci/base.sh")" == "$(git mktree </dev/null)" ]]
  harness=(bash scripts/ai-harness.sh check)
  "${harness[@]}"
  reject env AI_HARNESS_BASE_REF=missing-ref "${harness[@]}"
  echo 'if true; then' > scripts/lib/bad.sh
  reject "${harness[@]}"
  echo 'true' > scripts/lib/bad.sh
  echo '// TODO unreferenced debt' > src/chat/test.ts
  git add src/chat/test.ts
  git -c user.email=ci@example.invalid -c user.name=CI -c commit.gpgsign=false commit -qm change
  reject env AI_HARNESS_BASE_REF="$PR_BASE_SHA" "${harness[@]}"
  echo '// TODO docs/testing-strategy.md' > src/chat/test.ts
  AI_HARNESS_BASE_REF="$PR_BASE_SHA" "${harness[@]}"
)
cat > "$fixture/test-bin" <<'EOF'
#!/usr/bin/env bash
if [[ "$*" == *--list* ]]; then echo 'fixture: test'; exit; fi
if [[ "${FAIL:-}" == 1 ]]; then echo "fixture panic"; exit 101; fi
echo 'test fixture ... ok'
echo "test result: ok. ${COUNT:-1} passed; 0 failed; 0 ignored; 0 measured"
EOF
chmod +x "$fixture/test-bin"
exact=(bash scripts/ci/exact-test.sh "$fixture/test-bin")
"${exact[@]}" fixture
reject "${exact[@]}" renamed
reject env COUNT=0 "${exact[@]}" fixture
status=0
FAIL=1 "${exact[@]}" fixture > "$fixture/result.log" || status=$?
test "$status" = 101
grep -Fx "fixture panic" "$fixture/result.log"
echo "CI negative controls: OK"
