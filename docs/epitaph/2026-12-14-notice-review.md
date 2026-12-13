---
date: 2026-12-14
topic: notice-review
branch: codex/notice-review
status: active
---

# 通知人工审批

接续[通知定位](2026-12-14-notice-target.md)。[通知接口](../api-web.md#个人通知中心)与[验收](../testing-strategy.md#b42-个人通知中心)保持一致。

待审通知和实际决策共享队列权限判断。普通成员只处理本人有权限的任务，目标相关任务保留管理权限限制。待审通知不公开审查指令。

确认组件由隔离群派给 OpenCode 起草。保留同步防重锁，请求结束后返回列表并刷新。裁判独立验证拒绝、批准、取消和其他人已经决定的情况。
