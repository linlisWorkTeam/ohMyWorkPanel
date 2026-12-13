---
date: 2026-12-13
topic: goal-lifecycle
branch: codex/goal-lifecycle
status: active
---

# 项目目标与用户终验

承接[三层跨群协作](2026-12-13-collaboration-depth.md)。[用户说明](../reference/project-goals.md)和[验收问答](../reference/business-baseline/decisions.md)记录目标占用、版本和终验决定。

- 旧服务默认限制 20 轮，同群能启动两个草稿。旧判定会把含有达成标记的普通文字当作完成，且缺少用户终验。旧桌面默认布局没有创建入口。
- [Web 用例](../../scripts/ci/goal-lifecycle.mjs)使用临时项目群和回环响应，核对重复推进、逐轮批准与终验分离、退回、重放和冷启动。Web 和桌面在后台调度启动前恢复旧状态。
- 回归时核对应用冷启动和最小化的差异。不要把历史目标重置为草稿，也不要从工具输出推断用户终验。
- [B25–B26](../reference/business-baseline/04-goals.md#b25)的委派、优先级、子任务失败和对话干预另行验证。普通任务仍受原队列和群规则控制。
