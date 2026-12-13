---
date: 2026-12-13
topic: group-archive
branch: codex/group-archive
status: active
---

# 归档确认与任务终止

接续[群名与群头像](2026-12-13-group-profile.md)。归档和恢复需先预览工作。服务端在同一写事务中重查身份与活动工作，提交后才向运行中的适配器发送中断信号。恢复不会自动重放被取消的任务。见[归档和恢复验收](../reference/business-baseline/invite-ci.md#归档和恢复)。

后续逐项验证归档群的管理写入与后台写入限制。永久删除与归档分开处理，不能复用归档确认值。保留账号、共享工作区、Git 仓库和长期记忆。
