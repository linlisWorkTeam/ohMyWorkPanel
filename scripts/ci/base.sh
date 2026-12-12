#!/usr/bin/env bash
set -euo pipefail
case "$GITHUB_EVENT_NAME" in
  pull_request) base=${PR_BASE_SHA:?missing pull request base} ;;
  push) base=${PUSH_BEFORE:?missing previous push SHA} ;;
  workflow_dispatch) base=0000000000000000000000000000000000000000 ;;
  *) exit 1 ;;
esac
if [[ "$base" == 0000000000000000000000000000000000000000 ]]; then
  git mktree </dev/null
else
  [[ "$base" =~ ^[0-9a-f]{40}$ ]]
  git rev-parse --verify "$base^{commit}"
fi
