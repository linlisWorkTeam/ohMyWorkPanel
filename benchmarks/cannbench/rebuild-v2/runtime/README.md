# Runtime configuration templates

These files contain configuration references, not credential values. Supply `OpenCode_Go` through your own environment and log Codex in with ChatGPT. Do not include auth files in a delivery.

- `opencode.json`: OpenCode 1.19.6 configuration; set `OPENCODE_CONFIG` to its absolute path. Both primary and small model use `go-fixed/deepseek-v4.1-flash`.
- `dsh-cordis.patch.yml`: DeepSeek Harness 0.2.2-rc.5 headless profile patch. Place it as `$DSH_HOME/profiles/headless/cordis.patch.yml`. It configures the existing `llm-pi-ai` entry rather than adding a duplicate, and disables unrequested auxiliary model providers.
- `codex-workspace.sh`: optional local executable wrapper for the administrator's implementation task. Set `CODEX_REAL_CLI` to the real installed Codex executable and make the script executable. It adds only `--sandbox workspace-write` to `exec`; it does not change provider/login or disable all sandboxing. Do not put the wrapper in PATH under the same `codex` name as its fallback.

Build the framework's `ohmyworkpanel-local-task` binary from PR #25. Create the group and members in an isolated panel instance, explicitly grant the candidate workspace, and configure each CLI executable/model. Use `OHMYWORKPANEL_CODEX_NATIVE_AUTH=1` for Codex. Run the explicit local task entry with its documented `--db`, `--group`, `--agent` and `--prompt-file` arguments. Current UI refreshes read completed native records; it does not automatically consume Web queues using host credentials.

The tested long-batch timeout is 3600 seconds; the earlier 900-second runs timed out and are retained as failures. These templates do not grant official submission or NPU evaluation permission. See the role and review records in `evidence/`.
