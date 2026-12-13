---
date: 2026-12-13
topic: host-resources
branch: codex/host-resources
status: active
---

# 主机资源

接续[已上报费用](2026-12-13-monitor-cost.md)。[主机采样](../api-web.md#主机采样)仅限管理员。CPU 和网络通过两次计数差计算，采用单独的可用内存与面板数据盘空间。进程指标仍按旧接口读取。

[验收入口](../../scripts/ci/platform-monitor.mjs)检查真实主机样本。计数回退或接口集合变化时速率未知，后续阈值判断须跳过未知值。
