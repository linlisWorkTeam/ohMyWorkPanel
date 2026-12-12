---
date: 2026-12-13
topic: structured-agent-handoffs
branch: codex/structured-agent-handoffs
status: active
---

# 结构化交接与委派汇总

接续[有序派发](2026-12-12-ordered-project-queue.md)。范围为 B07 与 B04 的委派汇总。关联[验收约定](../reference/business-baseline/review.md)和[交接协议](../reference/agent-handoffs.md)。

- [完成事务](../../src-tauri/src/groups/completion.rs)提交结果、审查和下游任务。旧实现从原始输出查找任意 @，一次审查会重复派发。现仅在可见最终回复的独立指令行处理，忽略代码、思考及工具内容。审查通过后才发布待审产物。
- [交接](../../src-tauri/src/groups/handoff.rs)用已有运行事件存储 A2A 信封与接收记录，领取任务时验证来源并绑定。重试只沿本群同根同接收者追溯。卡片由服务端投影，两套界面均不把聊天正文当凭证。
- [委派](../../src-tauri/src/groups/delegation.rs)检查已分配的目标、父任务产物及深度。最新尝试全部完成后由管理员汇总一次，汇总自身不再次委派。
- 临时库回归覆盖审查重复、事务失败、隔离、重启、重试、汇总和 Web 群授权。浏览器受控验收七项内容和未交接原因。打包服务用双 Mock 验证缺少交接时继续执行并在重启后展示卡片。验证不衡量外部模型的指令遵从率。
- 后续 B08～B09 实现普通任务失败待决、插队和等待项操作。B13 审查规则、自动返工和人工决策仍需单独验证。
