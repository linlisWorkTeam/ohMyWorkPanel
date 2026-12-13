---
date: 2026-12-13
topic: invited-configuration
branch: codex/invited-configuration
status: active
---

# 受邀成员与服务器配置

接续[受邀注册与撤销](2026-12-13-invited-registration.md)。范围见[受邀访问验收](../reference/business-baseline/invite-ci.md)和[决策记录](../reference/business-baseline/decisions.md)。

- [Web 路由](../../src-tauri/src/web.rs)按平台管理员身份核对目录、成员模型和运行设置。用户自己的界面偏好独立保留。
- [Web 联调](../../scripts/ci/invited-configuration.mjs)在完成入群后验证成员的真实请求、模拟模型响应和交付物，移除成员后仍用原令牌验证权限收回。
- 下一步核对旧任务控制、普通聊天群发起人、反馈和旧项目管理接口的权限。关注同群其他人的任务和无直接发起人的后台任务。
