---
date: 2026-12-13
topic: goal-assignments
branch: codex/goal-assignments
status: active
---

# 目标计划与委派

续[目标与用户终验](2026-12-13-goal-lifecycle.md)。[用户说明](../reference/project-goals.md)解释执行顺序和批准时机，[验收问答](../reference/business-baseline/decisions.md)记录取舍。

- 旧服务未将子任务交回管理员复查。检查[计划协议](../../src-tauri/src/goals/work/protocol.rs)和[派发逻辑](../../src-tauri/src/goals/scheduler_adapter/assignment.rs)时，要一起检查逐轮批准、指令来源、受托人状态和持久化回执。
- 桌面测试第一次选中了隐藏的系统成员。保持系统角色不变，另建普通成员做正向验收。[调度测试](../../src-tauri/src/scheduler/goal_tests/delegation.rs)直接覆盖隐藏成员和系统锁定成员被拒绝。
- [回环测试](../../scripts/ci/goal-lifecycle.mjs)按顺序模拟派发、失败、原人重试、改派和复查。由用户终验。回传给用户的任务记录、聊天和消息分频道都要检查。
- 检查跨群上下文时发现普通成员也能读取全局日志，旧服务返回 HTTP 200。[邀请链路](../../scripts/ci/invite-startup.mjs)包含读取、计数和清空的授权验证。
- 下一步按 [B26](../reference/business-baseline/04-goals.md#b26)补普通对话干预。修改目标或验收标准需要防止旧计划和终验继续生效。
