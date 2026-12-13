---
date: 2026-12-13
topic: cli-sessions
branch: codex/cli-sessions
status: active
---

# CLI 会话复用

接续[对话调整](2026-12-13-goal-changes.md)。[会话范围](../reference/cli.md)与[验收问答](../reference/business-baseline/decisions.md)说明隔离边界。

- 原先同一成员切换版本后，共用字段会覆盖上个版本的标识。旧记录不能证明所属工作区，首次执行应重新建立。检查[调度回归](../../src-tauri/src/scheduler/cli_session_tests.rs)时同时验证换目录再切回、迟到响应和模型调整。
- [适配器](../../src-tauri/src/agents/adapters/mod.rs)仅用明确的会话标识恢复。检查执行参数和结构化回执时使用临时可执行文件，禁止依赖开发机登录态。
- [Web 回归](../../scripts/ci/web-smoke.mjs)在重启前写入临时测试标记，核对成员和运行等接口不会带出旧标识。Web Runner 仍使用临时主目录。
- 接下来核对 [B27 与 B28](../reference/business-baseline/04-goals.md#b27) 的项目记忆、知识检索和管理员维护权限。
