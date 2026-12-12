# 业务规则一致性审查

[返回验收基线](README.md) · 2026-12-12

本次将产品答复、现有实现和待定解释分开记录。相同业务约束可以影响多条链路。下列关联项后续可共用验证，统计时保留原编号。

## 已能区分的边界

| 关联规则 | 适用范围与处理 |
| --- | --- |
| [BR-002](01-entry.md#br-002)、[BR-012](01-entry.md#br-012)、[BR-017](01-entry.md#br-017)、[BR-302](06-agents.md#br-302)、[BR-303](06-agents.md#br-303) | 本地建管理员在向导之前。允许跳过向导。零可用 Agent 时不能进入默认群或建项目群。只有 ChatBot 时可体验引导群，仍缺项目群执行者。 |
| [BR-025](01-entry.md#br-025)、[BR-026](01-entry.md#br-026)、[BR-119](03-delivery.md#br-119)、[BR-121](03-delivery.md#br-121) | 引导群不绑定真实目录。正式项目群必须选已存在的目录。桌面端选本机目录，网页端选部署主机目录。Git 可以不绑定。 |
| [BR-030](01-entry.md#br-030)、[BR-101](02-queue.md#br-101)、[BR-232](05-access.md#br-232)、[BR-296](06-agents.md#br-296) | 人类创建者管理群规则，平台管理员管理部署和账号。管理员 Agent 承担调度、审查和移交，不能代替人类行使审批权。ChatBot 不能担任管理员。 |
| [BR-034](01-entry.md#br-034)、[BR-035](01-entry.md#br-035)、[BR-036](01-entry.md#br-036)、[BR-040](01-entry.md#br-040)、[BR-042](01-entry.md#br-042) | 没有 @ 时默认交管理员。只 @ Claude Code 时只派给 Claude Code。多个 @ 按出现顺序串行。同群只有一个执行位，不同群即使共享目录也可并行。 |
| [BR-044](01-entry.md#br-044)、[BR-099](02-queue.md#br-099)、[BR-174](03-delivery.md#br-174)、[BR-189](04-goals.md#br-189) | 普通失败暂停等用户。审查返工最多三次。Goal 子任务由管理员调整。跨群请求另行处理，三类次数不能互相套用。 |
| [BR-089](02-queue.md#br-089)、[BR-126](03-delivery.md#br-126)、[BR-134](03-delivery.md#br-134)、[BR-136](03-delivery.md#br-136)、[BR-188](04-goals.md#br-188) | 普通成功可直接完成。Roadmap 首次执行前须用户批准，执行中用户修改免重审。版本交付与 Goal 达成均有独立的用户终验。 |
| [BR-115](03-delivery.md#br-115)、[BR-141](03-delivery.md#br-141)、[BR-143](03-delivery.md#br-143)、[BR-145](03-delivery.md#br-145) | 建群默认有初始版本。发布后锁定，允许暂时没有活动版本。新开发需求先提示用户创建，确认前不执行。 |
| [BR-150](03-delivery.md#br-150)、[BR-153](03-delivery.md#br-153)、[BR-159](03-delivery.md#br-159)、[BR-167](03-delivery.md#br-167) | Git 默认仅提交，推送及合并需批准。同目录允许整工作区提交，不能据此推定已授权读取其他群的业务上下文。 |
| [BR-182](04-goals.md#br-182)、[BR-188](04-goals.md#br-188)、[BR-195](04-goals.md#br-195)、[BR-196](04-goals.md#br-196) | Agent 可自行停止推进，进入等待用户的暂停态。用户决定最终完成或终止，进程重启不能替用户决定。 |
| [BR-197](04-goals.md#br-197)、[BR-270](05-access.md#br-270)、[BR-282](06-agents.md#br-282)、[BR-283](06-agents.md#br-283) | 同群同一 Agent 正常复用会话。改角色或模型保留，换工作目录或 CLI 重建。跨对话的内容隔离仍需明确。 |
| [BR-236](05-access.md#br-236)、[BR-246](05-access.md#br-246)、[BR-247](05-access.md#br-247)、[BR-250](05-access.md#br-250)、[BR-265](05-access.md#br-265)、[BR-286](06-agents.md#br-286) | 移除或禁用用户时收回访问，已运行任务继续，等待任务取消。移除执行 Agent 要等待运行完成。整个群确认归档或删除时终止活动工作。 |
| [BR-361](07-desktop.md#br-361)、[BR-363](07-desktop.md#br-363)、[BR-366](07-desktop.md#br-366)、[BR-367](07-desktop.md#br-367) | 以最后确认的范围为准。无用户级全量备份、恢复和迁移，保留更新内部保护。Agent 配置导入独立存在。 |
| [BR-309](06-agents.md#br-309)、[BR-310](06-agents.md#br-310)、[BR-368](07-desktop.md#br-368)、[BR-372](07-desktop.md#br-372) | 取消宣传功能，保留 Playground。扩展和 Live 暂不对外展示。内部插件及 A2A 能力与外部入口分开判断。 |

## 需要共同确认的边界

这些情形先保留为问题。表中建议仅用于后续对齐，不作为已批准的门禁条件。

| 关联规则 | 尚需确认的实际情形 |
| --- | --- |
| [BR-045](01-entry.md#br-045)、[BR-048](01-entry.md#br-048)、[BR-049](01-entry.md#br-049)、[BR-050](01-entry.md#br-050)、[BR-051](01-entry.md#br-051)、[BR-197](04-goals.md#br-197) | 同一对话允许看到前序结果，补充答复又要求前两种情况经交接。建议把同条多 @ 和连续独立消息视为各自独立派发，引用与主动委派建立关联。还要确认以什么标识认定同一对话，以及复用 CLI 会话时如何避免带入无关结果。 |
| [BR-054](01-entry.md#br-054)、[BR-056](01-entry.md#br-056)、[BR-058](01-entry.md#br-058)、[BR-059](01-entry.md#br-059) | 建议由 Agent 判断交接必要性，系统负责传输与展示。若 Agent 明确判断无需交接，接收方是否也要看到未交接提示？结构化字段的必填范围需复核。 |
| [BR-071](02-queue.md#br-071)、[BR-073](02-queue.md#br-073)、[BR-074](02-queue.md#br-074)、[BR-112](02-queue.md#br-112) | 运行中不抢占，暂停时插队立即执行。插队成功恢复队列后，原失败项保留待决还是自动重试？用户插队与返工同时到达时谁先执行？ |
| [BR-107](02-queue.md#br-107)、[BR-161](03-delivery.md#br-161)、[BR-167](03-delivery.md#br-167)、[BR-203](04-goals.md#br-203)、[BR-267](05-access.md#br-267) | 同目录群允许共享文件，规则与业务上下文应隔离。项目知识哪些可直接检索，哪些必须经 A2A？删除群后保留的长期记忆由谁管理、谁能读取？ |
| [BR-173](03-delivery.md#br-173)、[BR-174](03-delivery.md#br-174)、[BR-175](03-delivery.md#br-175) | 确认的是最大深度三层。重试次数、退避、从哪层计数、拒绝和超时是否同策略仍需明确。重试三次和禁止环路只是此前建议。 |
| [BR-217](05-access.md#br-217)、[BR-231](05-access.md#br-231)、[BR-259](05-access.md#br-259)、[BR-274](05-access.md#br-274) | 创建者与平台管理员不是同一人时，谁能更换管理员 Agent 或工作目录？规则编辑仍按仅创建者处理。 |
| [BR-284](06-agents.md#br-284)、[BR-285](06-agents.md#br-285)、[BR-286](06-agents.md#br-286)、[BR-294](06-agents.md#br-294)、[BR-295](06-agents.md#br-295) | 等待删除期间是否立即禁止新派发？建议禁止。运行前如何判定模型不可用，以及是否允许用户主动改模型重试，也需明确。 |
| [BR-347](06-agents.md#br-347)、[BR-381](07-desktop.md#br-381)、[BR-382](07-desktop.md#br-382)、[BR-385](07-desktop.md#br-385) | 桌面系统通知、托盘、开机启动和安装更新有平台限制。建议把网页对等范围限定在共享业务流程，移动端另验操作可达性。 |

## 会影响后续测试设计的实现差异

| 现有证据 | 若继续沿用的影响 |
| --- | --- |
| [不同 Agent 可同时启动的测试](../../../src-tauri/src/scheduler.rs#L1550)与[建队顺序](../../../src-tauri/src/scheduler.rs#L142) | 与 [BR-037](01-entry.md#br-037)、[BR-040](01-entry.md#br-040) 相反。仅靠创建时间排序还不能保证同一时刻多次 @ 的稳定顺序。 |
| [数据库启动恢复测试](../../../src-tauri/src/db.rs#L2746)、[调度恢复测试](../../../src-tauri/src/scheduler.rs#L1559)和[失败重试](../../../src-tauri/src/routing/mod.rs#L234) | [BR-061](02-queue.md#br-061)、[BR-070](02-queue.md#br-070)、[BR-085](02-queue.md#br-085) 要求人工决定后续。保留已取消记录仍有价值，自动恢复未完成工作的预期需要另行评估。 |
| [Goal 达成立即完成](../../../src-tauri/src/goals/mod.rs#L356)与[预算停止测试](../../../src-tauri/src/goals/mod.rs#L365) | 现有测试固定了 [BR-181](04-goals.md#br-181)、[BR-188](04-goals.md#br-188)、[BR-196](04-goals.md#br-196) 所反对的终态。每轮审批无法代替最终验收。 |
| [群消息校验](../../../src-tauri/src/web.rs#L1366)、[运行列表](../../../src-tauri/src/web.rs#L1405)、[取消运行](../../../src-tauri/src/web.rs#L1415)与[实时转发](../../../src-tauri/src/web.rs#L768) | [BR-215](05-access.md#br-215)、[BR-229](05-access.md#br-229)、[BR-237](05-access.md#br-237) 需要同时检查成员身份、任务所有权和已连接会话。仅凭群列表隐藏得不出已撤权的结论。 |
| [Wave 收尾](../../../src-tauri/src/workflow.rs#L597)、[发布写入](../../../src-tauri/src/workflow.rs#L638)与[Roadmap 更新](../../../src-tauri/src/workflow.rs#L401) | [BR-135](03-delivery.md#br-135)、[BR-139](03-delivery.md#br-139)、[BR-145](03-delivery.md#br-145) 需要区分待验收、待发布、已发布。当前直接进入待发布，更新入口也未锁定已发布记录。 |
| [旧界面更新提示](../../../src/App.tsx#L2125)、[默认工作台](../../../src/App.tsx#L1283)和[安装器](../../../src-tauri/src/commands/update.rs#L187) | 仅检查函数存在会高估 [BR-353](07-desktop.md#br-353) 的覆盖。仍需分别验证默认界面的操作入口、Windows 安装流程和 Linux 交付。 |

下一轮共同排定优先级时，建议先讨论多用户权限、同群串行及异常恢复。这些问题分别影响数据可见性、执行顺序和重复写入。本文未改动旧测试，也未将待定解释加入必过检查。
