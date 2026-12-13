---
date: 2026-12-13
topic: log-privacy
branch: codex/log-privacy
status: active
---

# 平台日志脱敏

接续[监控告警](2026-12-13-monitor-alerts.md)。[日志访问](../api-web.md#平台日志脱敏)和调试工具复用相同的内容限制。历史数据库及其备份仍可能含有旧版原文。

[验收](../testing-strategy.md#b41-平台日志脱敏)覆盖持久化和读取。后续搜索和导出仅使用安全字段，禁止在原始正文上搜索。
