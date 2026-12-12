---
date: 2026-12-12
topic: project-group-creation
branch: codex/project-group-creation
status: active
---

# 项目群目录、团队和管理员

接续[桌面引导群](2026-12-12-desktop-guide-group.md)，本批覆盖 [B03](../reference/business-baseline/01-entry.md#b03) 及项目群管理员不能直接移除的约束。复测入口见[测试策略](../testing-strategy.md)。

- [新建群表单](../../src/groups/CreateGroupForm.tsx)由两套布局共用。选择真实绝对目录、手动选人或应用全员模板。第一位是默认管理员，换管理员会调整顺序。同一目录可用于多个项目群。
- [创建事务](../../src-tauri/src/groups/project.rs)在桌面与 Web 使用原来的有序 presetRoles 数组。校验和成员写入失败均回滚。Web 服务重新校验管理员，执行器的工作区授权仍须单独配置。
- [团队来源](../../src-tauri/src/groups/team.rs)只允许本机受支持的 CLI。新桌面要求同时在引导群激活。Web 仅在 Linux Runner 受信任的工具目录发现可选 CLI，不从服务器个人主目录导入凭据。新桌面项目中选入 Codex 时继承向导的本地密钥、服务地址和模型，不复制其他群的配置。
- [项目群管理](../../src-tauri/src/groups/admin.rs)要求管理员为本群活跃、未锁定的 CLI，不能直接移除或清空。聊天群可以设置默认回复者。引导群仅有 ChatBot 时仍可直接对话，机器人不获得管理员身份。
- 修复前复现了缺少目录选择器、Windows 根目录缺少盘符、空团队仍可创建项目、错误预置角色及项目群管理员可被清空或删除。验证使用临时库、临时目录、受控 IPC 和独立 Web 服务。未调用真实模型，不代表已取得外部账号授权。
- 后续 B04 聚焦真实派发、同毫秒提及的顺序和同群串行。B34 的跨管理员交接、B35 的任务结束后移除仍需单独实现。
