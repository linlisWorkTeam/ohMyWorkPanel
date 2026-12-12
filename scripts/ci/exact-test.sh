#!/usr/bin/env bash
set -euo pipefail
bin=$1 name=$2
shift 2
"$bin" --ignored --list | grep -Fx "$name: test"
status=0
result="$("$@" "$bin" --exact --ignored "$name" --color never)" || status=$?
printf '%s\n' "$result"
if (( status != 0 )); then exit "$status"; fi
grep -Fx "test $name ... ok" <<<"$result" >/dev/null
grep -F 'test result: ok. 1 passed; 0 failed; 0 ignored;' <<<"$result" >/dev/null
