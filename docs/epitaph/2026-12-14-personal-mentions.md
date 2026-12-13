---
date: 2026-12-14
topic: personal-mentions
branch: codex/personal-mentions
status: active
---

# 个人提及

接续[个人通知中心](2026-12-14-notification-center.md)。[通知接口](../api-web.md#个人通知中心)复用派发时已保存的提及关系。读取时重新核对席位，用户离群后不能从旧通知获取消息正文。

[验收](../testing-strategy.md#b42-个人通知中心)覆盖真实提及与同名纯文本。后续继续补精确跳转和审批权限。

本次尝试用隔离的 WorkPanel 群派工。OpenCode 经 OpenCode Go 的 DeepSeek V4.1 Flash 提交查询草案。首稿排除了未绑定账号的群主，返工稿误用不存在的字段。最终合并两稿的关联条件与绑定参数，补上席位类型检查，用独立测试判定结果。模型调用不进入门禁。
