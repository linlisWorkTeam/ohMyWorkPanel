---
date: 2026-12-13
topic: review-rework-decisions
branch: codex/review-rework-decisions
status: active
---

# 审查驳回与返工

接续[群规则与审查触发](2026-12-13-project-rule-gates.md)。[问答与推荐方案](../reference/business-baseline/decisions.md)记录采用的判断、依据和验证方式。继续后面的业务链路时更新这份清单。用户已授权按推荐选择，保留此前已明确的限制。

- [完成事务](../../src-tauri/src/groups/completion.rs)和[管理员决策](../../src-tauri/src/groups/rework.rs)共同处理批准、驳回和返工。只有指定任务的明确回复有效。用户先决定时，晚到的审查或管理员答复不能重开已经处理的任务。管理员失败、取消、换人或执行中断时转人工。
- [上下文](../../src-tauri/src/groups/review_context.rs)核对所属群、根消息、执行者和原始输出。返工从原执行者的输入、历史、相关经验和 ChatBot 窗口继续，按最新群规则复审。严禁把同根的其他执行者或换人前的私有上下文拼到返工指令中。
- [队列](../../src-tauri/src/groups/queue.rs)只允许手动插队穿过暂停。自动返工与管理员决策排在普通等待项之前。单链最多三轮自动返工。等待项和中断恢复由临时数据库测试覆盖。
- [运行结果](../../src/chat/RunResult.tsx)标注首次交付、管理员决策和返工次数。只展示公开意见。原运行超出当前查询范围时给出提示。Web 冒烟在停服的临时库将两个 Mock 角色替换为回环 HTTP 适配器，依次校验执行、审查、管理员决定、返工、复审和含糊答复转人工。
- 下一步处理 [B15 版本归属](../reference/business-baseline/03-delivery.md#b15)。需要兼容旧项目多版本和没有 Git 仓库的情况。
