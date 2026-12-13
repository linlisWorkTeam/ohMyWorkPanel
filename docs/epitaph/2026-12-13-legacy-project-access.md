---
date: 2026-12-13
topic: legacy-project-access
branch: codex/legacy-project-access
status: active
---

# 旧项目管理权限

接续[任务归属与消息反馈](2026-12-13-personal-controls.md)。未受邀账号读取其他群的项目汇总原先返回 200，旧界面也向普通成员提供管理按钮。[双项目验收](../reference/business-baseline/invite-ci.md#旧项目的阅读与编排)覆盖旧接口、浏览器和移除后的访问。

[项目接口](../../src-tauri/src/web/project_management.rs)从数据库查找实际项目。[编排内核](../../src-tauri/src/orchestrator.rs)复查引用关系、待审状态和新任务记录的管理授权。升级前没有保存授权人的任务只能检查实体归属，无法追溯当时的操作者。暂停不取消正在运行的任务，恢复不能重复执行已经成功的工作。

下一步核对 B31，再登录时旧会话及其已有实时连接必须失效。
