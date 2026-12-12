# Native runtime reproduction notes

- Build `ohmyworkpanel-web` and `ohmyworkpanel-local-task` with `--no-default-features` from PR #25.
- Start the Web server with its own data directory, administrator password file, runner config and unused ports. Do not share production databases or ports.
- Create linlisWorkTeam through authenticated HTTP, add Codex/OpenCode/DeepSeek Harness, set Codex administrator and an explicitly granted project workspace.
- OpenCode 1.19.6: configure a single enabled `go-fixed` OpenAI-compatible provider at `https://opencode.ai/zen/go/v1`, read `{env:OpenCode_Go}`, set both primary and small model to `go-fixed/deepseek-v4.1-flash`.
- DeepSeek Harness 0.2.2-rc.5: configure the EXISTING `llm-pi-ai` plugin (do not insert a duplicate); use provider `go-fixed`, API `openai-completions`, `apiKeyEnv: OpenCode_Go`, same endpoint/model. Disable DeepSeek direct/account providers, session-title model and web-search model. This avoids unrequested auxiliary model calls.
- Codex uses its own ChatGPT login and `OHMYWORKPANEL_CODEX_NATIVE_AUTH=1`. `codex login status` alone does not prove the token works: run an actual task. If the CLI reports revoked refresh token/401, reauthenticate with the user's device authorization. Never substitute Codex_Api.
- A local task launcher allowlists normal runtime environment and required platform metadata. Only Go agents receive OpenCode_Go. CodeBench_Token, Codex_Api and GitHub credentials are not intentionally forwarded by the launcher. CLI credentials stay outside project/package directories.
- Invoke the local single-task binary explicitly for each step. Its run IDs and output messages are panel-native records, not bridge notices. It does not auto-delegate, consume another queue or grant human approval.
- Check actual tool records separately from model summaries. Export only the chosen commands/results and final feedback; exclude private reasoning, account identifiers, auth codes, credential files and raw databases.
- Keep all failures, model/provider choices, source hashes, commands, exit codes and test scope in sanitized evidence. CPU interpreter and offline CUDA compilation are not 950DT evidence.
- Use the read-only RSI HTTP snapshot to collect states/feedback. Upload final bytes through message attachment API and verify the downloaded SHA-256. Complete guide review before requesting user final approval.

- The initial native task timeout was 900 seconds. First-round 15-operator tasks timed out with source files retained; the isolated instance setting was raised to 3600 seconds and fresh native continuation runs were recorded. The failed records were not overwritten.
- To use the administrator for a disjoint implementation batch, a task-local executable wrapper adds `--sandbox workspace-write` to Codex exec; the isolated profile executable was updated by the local administrator because no HTTP executable-edit endpoint exists. ChatGPT auth, Web Runner isolation and API routes are unchanged. The observed Codex turn policy is workspace-write with network disabled, scoped to the candidate workspace.
