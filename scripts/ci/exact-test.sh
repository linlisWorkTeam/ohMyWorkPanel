#!/usr/bin/env bash
set -euo pipefail
bin=$1 name=$2
shift 2
"$bin" --ignored --list | grep -Fx "$name: test"
result="$("$@" "$bin" --exact --ignored "$name" --color never)"
printf '%s\n' "$result"
grep -Fx "test $name ... ok" <<<"$result" >/dev/null
grep -F 'test result: ok. 1 passed; 0 failed; 0 ignored;' <<<"$result" >/dev/null
