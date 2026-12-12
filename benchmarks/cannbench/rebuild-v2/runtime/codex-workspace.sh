#!/bin/sh
# Optional local project-write invocation; uses the existing ChatGPT login.
# Set CODEX_REAL_CLI to the installed Codex executable.
if [ "$1" = "exec" ]; then
  shift
  exec "${CODEX_REAL_CLI:-codex}" exec --sandbox workspace-write "$@"
fi
exec "${CODEX_REAL_CLI:-codex}" "$@"
