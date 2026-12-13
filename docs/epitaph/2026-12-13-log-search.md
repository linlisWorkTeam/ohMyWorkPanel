---
date: 2026-12-13
topic: log-search
branch: codex/log-search
status: active
---

# 实时日志搜索

接续[平台日志脱敏](2026-12-13-log-privacy.md)。新[查询接口](../api-web.md#实时日志搜索)供两套布局共用，按新增顺序确定可见集合，再按时间和 ID 排序，保留原有接口。

[验收](../testing-strategy.md#b41-实时日志搜索)关注跨页追加、历史记录过滤和清理后的快照失效。导出应保持同一查询和快照。
