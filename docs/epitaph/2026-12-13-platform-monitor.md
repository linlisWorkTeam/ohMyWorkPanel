---
date: 2026-12-13
topic: platform-monitor
branch: codex/platform-monitor
status: active
---

# 全局任务监控

接续[成员任务历史与用量](2026-12-13-scene-history.md)。[全局统计](../api-web.md#全局任务监控)以运行记录为单位，按需计算所选区间并复查平台管理员权限。仅展示有依据的耗时和 Token，不用当前成员设置推断过去的模型。

[真实网页验收](../../scripts/ci/platform-monitor.mjs)验证跨群数据和两个布局。后续核对模型、用户、版本、Goal 与费用凭据，再处理主机资源、告警和日志。监控查询不得改变运行状态。
