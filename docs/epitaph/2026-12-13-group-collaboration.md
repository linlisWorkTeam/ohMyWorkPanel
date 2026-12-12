---
date: 2026-12-13
topic: group-collaboration
branch: codex/group-collaboration
status: active
---

# 跨群协作请求与回应

接续[共享工作区快照](2026-12-13-workspace-snapshot.md)。[验收问答](../reference/business-baseline/decisions.md)第十八节记录 B21～B22 和邀请成员的实时事件访问范围。

- [协作协议](../reference/group-collaboration.md)限定六种请求范围。面板绑定真实用户、群和任务，目标群管理员 Agent 自行判断能否分享。仅已授权摘要能进入原 Agent 的后续任务。
- [临时库用例](../../src-tauri/src/groups/collaboration/tests.rs)检查双方权限和回执。[调度用例](../../src-tauri/src/scheduler/collaboration_tests.rs)检查输入隔离。CLI 自身的系统权限仍由运行环境控制。
- 初次验证时，浏览器缺少入口，真实 Web 请求没有发起方卡片。[回环测试](../../scripts/ci/web-smoke.mjs)覆盖等待、同意、拒绝和重启，检查双方查看到的内容。
- [邀请场景](../../scripts/ci/invite-startup.mjs)曾复现已登录的长连接收到未加入群的事件。沿用同一连接核对加入前、加入后、移除后的可见范围，包括在线状态。
- [下一阶段](../reference/business-baseline/03-delivery.md#b23)单独处理占用执行位、优先级、重试和调用深度。
