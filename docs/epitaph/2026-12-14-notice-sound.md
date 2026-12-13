---
date: 2026-12-14
topic: notice-sound
branch: codex/notice-sound
status: active
---

# 新通知声音提醒

接续[CLI 登录过期通知](2026-12-14-notice-login.md)。[通知接口](../api-web.md#个人通知中心)与[验收](../testing-strategy.md#b42-个人通知中心)保持一致。

声音使用 Web Audio 合成，不播放远程资源。每个工作台实例独立去重，未实现多标签页协调。测试验证调用与时序，不校验物理扬声器。
