---
date: 2026-12-13
topic: monitor-alerts
branch: codex/monitor-alerts
status: active
---

# 监控告警

接续[执行环境与在线人数](2026-12-13-runtime-monitor.md)。[阈值接口](../api-web.md#监控告警)使用平台统一设置，按当前主机样本和已上报回执判断。达到阈值时只提醒，保持任务状态不变。

[验收](../../scripts/ci/platform-monitor.mjs)覆盖两套布局。后续通知中心复用相同阈值和指标，按告警出现和恢复去重。不要在写事务中等待采样。
