---
date: 2026-12-13
topic: wave-acceptance
branch: codex/wave-acceptance
status: active
---

# 逐轮执行、版本验收和手动发布

接续[路线图审批](2026-12-13-roadmap-clarification.md)。[验收问答](../reference/business-baseline/decisions.md)第十一、十二节记录选择与原因。B17、B18 同批交付，确保最后一轮完成后可以走到用户终验和发布。

- [Wave 执行](../../src-tauri/src/workflow/wave/engine.rs)每次只启动一项。新审批默认预留一轮，保留显式指定的标题和顺序。管理员用 `!wave-plan` 规划 1 至 12 项任务，按次序走群队列和群规则。验收用 `!wave-check` 的 `next`、`complete` 或 `reject`。连续自动执行 32 轮后需人工确认。无效回复、取消、未通过审查不能自动推进。
- [执行上下文](../../src-tauri/src/workflow/wave/protocol.rs)按角色提供指令。有效的执行结果交给管理员验收。管理员换人、延迟返回、重启、暂停和队列决策需重新核对。用户手动修改路线图不重置已有审批和进度。
- [版本报告](../../src-tauri/src/workflow/report.rs)按归属运行汇总。已知耗时按运行累计，Token 只用执行器数据，未知项单列。按用户请求根统计进度。报告不扫描共享目录。每类清单最多保留 32 项，超过上限时标明截断。预验收和已由人工替代的审查不计入这份报告。
- [终验](../../src-tauri/src/workflow/acceptance.rs)要求当前管理员另行预验收，最终正文末行写 `!precheck {"decision":"pass","reason":"验证通过","issues":[],"risks":[]}`，也可明确 `reject`。用户只能对匹配当前版本及交付的报告作决定。终验通过后单独确认发布。旧待发布状态须补验，已发布版本保持只读。此处只记录发布，不操作 Git 远端。
- [Web 回归](../../scripts/ci/web-smoke.mjs)通过本机回环测试两轮派发、暂停及重启、修订与重新验收、终验和发布锁。曾复现手动跳步、纯文本事件导致首次派发失败，以及最后一轮审查尚未结算就生成报告导致签收依据立即失效。
- 下一步按 [B19](../reference/business-baseline/03-delivery.md#b19)补齐无版本请求等待和新版本继承，Git 写入与远端审批按 B20 独立处理。
