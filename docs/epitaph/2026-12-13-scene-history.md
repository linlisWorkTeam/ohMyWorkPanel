---
date: 2026-12-13
topic: scene-history
branch: codex/scene-history
status: active
---

# 成员任务历史与用量

接续[场景任务操作](2026-12-13-scene-operations.md)。[历史接口](../api-web.md#场景中的成员历史)按群和成员核验权限，游标按运行编号定位。一次读取在同一事务内统计完整历史，复用适配器 Token 回执检查。没有新增数据表。大群每次展开与翻页需要汇总全部历史，后续可根据实际成本优化。

[网页验收](../../scripts/ci/scene-dispatch.mjs)检查派发后的真实运行、切群与空历史。下一阶段的全局监控需要单独核对可见权限。
