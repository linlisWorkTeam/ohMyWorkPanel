---
date: 2026-12-13
topic: goal-changes
branch: codex/goal-changes
status: active
---

# 通过对话调整目标

接续[委派和计划](2026-12-13-goal-assignments.md)。[目标说明](../reference/project-goals.md)介绍用户决定，[验收问答](../reference/business-baseline/decisions.md)记录授权依据。

- [Web 对话回归](../../scripts/ci/goal-changes.mjs)用普通用户消息完成请求、采纳与拒绝。修改标准后验证旧终验失效，重启后不接受旧提案。
- Windows 旧版通过进程参数传给 curl 的中文内容在回环请求中已损坏。[适配器](../../src-tauri/src/agents/adapters/chatbot.rs)使用 UTF-8 标准输入，同时检查路径、引号和表情。取消和超时控制覆盖输入与输出。
- [调度授权](../../src-tauri/src/goals/changes/authority.rs)绑定当前消息与本群目标，普通聊天延续原会话。审核时检查候选信息是否仅本次有效、调整决定是否可重放。
- 接下来按 [B27 和 B28](../reference/business-baseline/04-goals.md#b27)检查会话复用、知识维护和跨群检索权限。
