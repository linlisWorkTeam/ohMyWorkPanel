---
date: 2026-12-13
topic: agent-retirement
branch: codex/agent-retirement
status: active
---

# 移除执行成员

接续[项目管理员交接](2026-12-13-manager-transfer.md)。正在执行的成员会保留到最后一个运行结束。取消等待项和设置待移除标记共用一个事务。调度、配置、委派和审批入口都需区分当前输出的归属和承接新工作的资格。详见[移除执行成员验收](../reference/business-baseline/invite-ci.md#移除执行成员)。

继续修改角色、会话和模型时，仍需拒绝更新待移除成员，保留其历史，避免影响共享同一 CLI 的其他成员。
