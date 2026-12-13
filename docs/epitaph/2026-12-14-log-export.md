---
date: 2026-12-14
topic: log-export
branch: codex/log-export
status: active
---

# 日志导出与清理

接续[实时日志搜索](2026-12-13-log-search.md)。[导出与清理](../api-web.md#日志导出与清理)共用脱敏查询和管理员权限。桌面保存路径只来自系统对话框，临时文件写完再发布为新文件。网页分批下载同一快照，数据变化须中止。

[验收](../testing-strategy.md#b41-日志导出与清理)覆盖实际浏览器下载与 SQLite 回滚。任务链查询仍需单独的授权与数据边界。
