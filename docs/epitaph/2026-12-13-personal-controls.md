---
date: 2026-12-13
topic: personal-controls
branch: codex/personal-controls
status: active
---

# 任务归属与消息反馈

接续[受邀成员与服务器配置](2026-12-13-invited-configuration.md)。见[验收](../reference/business-baseline/invite-ci.md)和[决策记录](../reference/business-baseline/decisions.md)。

- [任务权限](../../src-tauri/src/groups/queue_access.rs)在写事务内查真实发起人。聊天群直接任务没有项目群派发标记，按真实根消息和接收者核对。旧接口不得仅凭同群可见就接受代操作。
- [反馈权限测试](../../src-tauri/src/web/acl_tests/feedback.rs)覆盖冒名、跨群、失效成员和管理员。投票记录保留，撤权后原用户不能通过旧身份改票。
- [回环测试](../../scripts/ci/invited-configuration.mjs)使用两个当时均在群内的普通登录用户。模型连接保持至本人主动停止，再核对记录与授权。
- 后续检查旧项目管理接口的群授权，推进账号会话与群成员生命周期。
