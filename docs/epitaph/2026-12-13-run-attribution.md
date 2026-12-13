---
date: 2026-12-13
topic: run-attribution
branch: codex/run-attribution
status: active
---

# 运行归属

接续[全局任务监控](2026-12-13-platform-monitor.md)。[维度依据](../../src-tauri/src/operations/monitor/identity.rs)只关联同群的版本、发起身份和 Goal。执行时记录请求模型标识并绑定到输出。独立的本机发起凭据不能用来授予 Web 个人历史访问权。

[成员资料](../../scripts/ci/worker-profiles.mjs)、[场景派发](../../scripts/ci/scene-dispatch.mjs)和[目标流程](../../scripts/ci/goal-lifecycle.mjs)分别验证真实请求模型、发起人、版本和 Goal。成本统计需要独立的金额依据，不能将 Token 直接折算成费用。
