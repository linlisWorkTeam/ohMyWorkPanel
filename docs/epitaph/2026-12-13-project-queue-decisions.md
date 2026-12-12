---
date: 2026-12-13
topic: project-queue-decisions
branch: codex/project-queue-decisions
status: active
---

# 失败待决和项目队列

接续[交接与委派汇总](2026-12-13-structured-agent-handoffs.md)。本轮覆盖 [B08～B09](../reference/business-baseline/02-queue.md#b08) 及运行停止、重启中断后的待决状态。判定以[确认记录](../reference/business-baseline/review.md)为准。

- [队列](../../src-tauri/src/groups/queue.rs)通过原始用户消息区分独立需求。运行事件保存待决、处理记录和单项指令。群设置仅保存等待顺序与插队位置。普通队列需等所有待决项处理后才恢复。终止同一条需求会取消尚未执行的任务，保留运行中和已完成的历史，阻止产生新的委派。
- [授权](../../src-tauri/src/groups/queue_access.rs)将 Web 账号映射到本群原始发起人，判断权限和修改在同一事务中执行。旧取消和重试入口也需校验。桌面仍检查首次引导的群可见性。
- [运行生命周期](../../src-tauri/src/groups/queue_lifecycle.rs)把普通任务的失败与待决状态一并落库。已中断任务不会自动重放。原有工作流和老版本未标记任务沿用原先的恢复路径。更换执行者后按重试关系识别同一任务，避免遗漏新执行者自己原有的委派。
- [队列面板](../../src/chat/QueuePanel.tsx)供两套布局使用。受控浏览器覆盖管理者和普通成员。Web 服务冒烟使用回环 ChatBot 制造首次失败，验证重启、插队和补充指令重试，不访问外部模型。
- B10 继续验证运行中暂停与恢复、追加指令及静默提醒。自动返工的产生和优先级联动随 B11～B14 继续验证。
