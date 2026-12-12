---
date: 2026-12-13
topic: project-version-ownership
branch: codex/project-version-ownership
status: active
---

# 项目群版本归属

接续[审查驳回与返工](2026-12-13-review-rework-decisions.md)。持续维护[验收问答与推荐方案](../reference/business-baseline/decisions.md)。后续产品细节沿用已确认的业务口径，其余按推荐选择并记录理由。

- [版本核心](../../src-tauri/src/workflow/versions.rs)在创建项目的事务中写入初始规划版本。启动时只为从未建版的正式项目补建，已发布项目等待用户创建。旧项目多个候选须显式选择，未选中项保留原记录，使用既有设置表标记只读。
- [版本入口](../../src-tauri/src/workflow/access.rs)校验账号和群权限。Ask、Wave 派发在同一事务写版本状态、消息、提及、运行及版本关联，提交后通知并调度。网页普通用户无法从版本板获取同目录其他群的名称。
- [版本关联](../../src-tauri/src/groups/version_binding.rs)使用运行事件。已知的执行、派生和重试始终保留原归属。旧历史缺乏依据时不补猜。重启事件允许纯文本，损坏的版本关联会阻止该群发布。
- [Web 冒烟](../../scripts/ci/web-smoke.mjs)用隔离项目和本地回环服务运行完整返工链。模拟待发布状态后检查发布锁、重启和手动建版。B18 的预验收与终验另行验证。
- [浏览器门禁](../../scripts/ci/desktop-startup.mjs)检查两套布局的候选确认、无权限、只读历史、草稿及版本归属。无活动版本时页面保留未发送草稿，跨重启等待与继承留在 B19。
- 下一步补齐 [B15](../reference/business-baseline/03-delivery.md#b15) 管理员建议和可选 Git 引用。普通建版默认不取 HEAD，历史导入仍沿用旧逻辑。正式 Git 发布与远端操作审批在 B20 单独处理。
