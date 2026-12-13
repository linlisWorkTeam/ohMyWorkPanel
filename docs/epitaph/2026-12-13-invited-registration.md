---
date: 2026-12-13
topic: invited-registration
branch: codex/invited-registration
status: active
---

# 受邀注册与撤销

接续[云端管理员初始化](2026-12-13-cloud-bootstrap.md)。[验收](../reference/business-baseline/invite-ci.md)涵盖 BR-213、BR-214 和 BR-220 至 BR-225。[决策](../reference/business-baseline/decisions.md)记录旧邀请时限和并发撤销的处理方式。

- [邀请服务](../../src-tauri/src/accounts/invites.rs)复用现有表。发放时同时创建占位，注册时同时绑定并消耗。已登录用户接受同样要在事务内复核。旧链接保留原到期时间。
- [网页入口](../../src/accounts/InviteLanding.tsx)共用链接和邀请码的预览。新用户注册成功即加入，已有账号接受成功后才保存登录态。管理者撤销不能误删已接受的成员。
- [真实服务验收](../../scripts/ci/invite-startup.mjs)先确认无邀请不能注册，再验证受邀者入群、权限和持久化。浏览器日志不得输出真实令牌。
- 继续查[受邀成员权限](../reference/business-baseline/05-access.md#b30)，特别是读取任务、停止他人的运行、修改 Agent 配置或浏览服务器目录。
