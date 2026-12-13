---
date: 2026-12-14
topic: notice-system
branch: codex/notice-system
status: active
---

# 系统桌面通知

接续[新通知声音提醒](2026-12-14-notice-sound.md)。[通知接口](../api-web.md#个人通知中心)与[验收](../testing-strategy.md#b42-个人通知中心)保持一致。

不加新命令或数据库字段。应用运行期间由前端判断新增事件，主进程只接收固定空事件，限制重复呼叫。系统可能因免打扰设置抑制横幅。没有增加浏览器通知权限、Webhook 或邮件。系统横幅不提供审批，用户打开面板后操作。
