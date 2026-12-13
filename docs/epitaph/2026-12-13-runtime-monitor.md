---
date: 2026-12-13
topic: runtime-monitor
branch: codex/runtime-monitor
status: active
---

# 执行环境与在线人数

接续[主机资源](2026-12-13-host-resources.md)。[接口](../api-web.md#执行环境与在线人数)复用派发检查中的可执行文件查找。仅按内置 CLI 汇总，后续告警需区分明确登录过期与未验证。

[会话验收](../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs)覆盖会话撤销后仍有心跳的情况。取在线快照须释放注册表锁再读数据库，不在管理员读事务中等待在线锁。
