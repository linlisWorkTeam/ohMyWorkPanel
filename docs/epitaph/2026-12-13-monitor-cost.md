---
date: 2026-12-13
topic: monitor-cost
branch: codex/monitor-cost
status: active
---

# 已上报费用

接续[运行归属](2026-12-13-run-attribution.md)。[费用口径](../api-web.md#监控费用口径)区分已知、零和缺失。回执仅供管理员汇总，不在成员交付卡片返回。共用上下文读取边界，同一轮的累计用量不会重复计入。

[回环验收](../../scripts/ci/worker-profiles.mjs)核对两笔金额和模型归属。后续告警应单独标明费用不完整，不能据此自动终止任务。
