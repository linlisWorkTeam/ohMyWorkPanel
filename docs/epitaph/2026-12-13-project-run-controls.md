---
date: 2026-12-13
topic: project-run-controls
branch: codex/project-run-controls
status: active
---

# 运行中干预与中断恢复

接续[失败待决与队列](2026-12-13-project-queue-decisions.md)。本轮处理 [B10](../reference/business-baseline/02-queue.md#b10)，判定见[补充确认](../reference/business-baseline/review.md)。

- [运行操作](../../src-tauri/src/groups/run_control.rs)复用群与原始发起人授权。用户确认暂停后先提交中断状态和部分输出，再通知执行器停止。恢复会新建关联运行，已写入工作区的修改不会回滚。停止与中断均需用户继续决定。
- [接续执行](../../src-tauri/src/groups/continuation.rs)在完成事务中安排同一执行者处理追加指令，排在手动插队之后。仅最后一轮发布交接、委派和审查。沿重试来源核对输出和接收者，换人后禁止带入原执行者结果。提示词长度有限，超长上下文保留最近的追加记录和可见输出末尾。历史仍由 SQLite 保存。
- [调度器](../../src-tauri/src/scheduler.rs)按最近有效输出和明确继续等待的时间判断静默，心跳不计。达到五分钟只发一次提醒，继续等待和新输出都会重置。后台工作流保留原期限。
- [本地进程](../../src-tauri/src/agents/adapters/process.rs)处理 CLI 和 HTTP 请求的输出、退出与取消。Windows 启动后加入 Job Object，Linux 本地命令使用进程组，Web Runner 仍由原有隔离层控制。启动与加入 Job Object 之间极早产生的子进程可能不受管控。断开 HTTP 不能保证远端服务停止计算。
- [浏览器测试](../../scripts/ci/desktop-startup.mjs)覆盖确认、执行进度、工具日志、静默提醒和历史。打包服务使用[本机回环服务](../../scripts/ci/web-smoke.mjs)延后响应，验证追加、恢复、停止和连接关闭。静默阈值以可控时间测试。下一阶段处理 B11～B14 的交付结果、审查、返工和群规则。
