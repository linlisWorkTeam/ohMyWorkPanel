---
date: 2026-12-13
topic: cloud-bootstrap
branch: codex/cloud-bootstrap
status: active
---

# 云端管理员初始化

接续[主动检索](2026-12-13-context-reads.md)。[云端验收](../reference/business-baseline/cloud-ci.md)覆盖 BR-210 至 BR-212，[决策记录](../reference/business-baseline/decisions.md)记录设置码和身份沿用的理由。

- [Web 服务](../../src-tauri/src/main_server.rs)在启动运行时前取走引导环境变量。密码只供数据库初始化使用。旧密码文件仍可使用。
- [管理员设置](../../src-tauri/src/accounts/web_setup.rs)在新库首次填充前记录待设置状态，数据库只保留设置码摘要，重启轮换。一次性创建与状态清除需要原子提交，既有账号、降权账号及桌面身份均不能通过网页重设。
- [网页入口](../../src/accounts/CloudStartup.tsx)基于服务端状态切换。登录失败时保留登录入口，不能重复认领。[回环测试](../../scripts/ci/cloud-startup.mjs)覆盖冲突配置、错误码与并发提交。
- 继续核对 [B29–B30](../reference/business-baseline/05-access.md) 的邀请注册、撤销、受邀成员权限。当前仅待设置期间禁止注册。
