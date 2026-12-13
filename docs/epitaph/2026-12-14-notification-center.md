---
date: 2026-12-14
topic: notification-center
branch: codex/notification-center
status: active
---

# 个人通知中心

接续[执行链](2026-12-14-run-trace.md)。[通知接口](../api-web.md#个人通知中心)只返回账号可见的摘要。已读与群消息已读互相独立。提醒的去重标识不包含可读的消息、用户和路径。

[验收](../testing-strategy.md#b42-个人通知中心)核对按人隔离与状态恢复。后续按业务类型扩展通知源、跳转、审批、桌面和声音渠道。禁止把失败重试放进通知。
