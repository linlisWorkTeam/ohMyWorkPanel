# B08–B14 任务控制、审查与群规则

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b08"></a>

## B08 普通任务失败

执行失败 → 全群暂停 → 用户决策 → 继续或终止

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-061"></a>BR-061 | 普通任务失败后暂停群队列。 | 实现冲突 | 有自动重试、升级及继续调度路径。 [scheduler.rs L1171](../../../src-tauri/src/scheduler.rs#L1171) · [mod.rs L122](../../../src-tauri/src/routing/mod.rs#L122) · [scheduler.rs L567](../../../src-tauri/src/scheduler.rs#L567) |
| <a id="br-062"></a>BR-062 | 用户可直接重试。 | 已实现 | 创建关联原任务的新运行。 [db.rs L1932](../../../src-tauri/src/db.rs#L1932) · [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) |
| <a id="br-063"></a>BR-063 | 支持补充指令后重试。 | 未实现 | 复用原输入，无追加字段。 [db.rs L1932](../../../src-tauri/src/db.rs#L1932) |
| <a id="br-064"></a>BR-064 | 用户可换 Agent 执行。 | 未实现 | 重试复用原执行者。 [db.rs L1932](../../../src-tauri/src/db.rs#L1932) |
| <a id="br-065"></a>BR-065 | 可跳过失败项并继续。 | 未实现 | 缺少暂停决策入口。 [scheduler.rs L567](../../../src-tauri/src/scheduler.rs#L567) |
| <a id="br-066"></a>BR-066 | 可终止本次任务链。 | 部分实现 | 可取消单次运行，未覆盖整链。 [chat.rs L209](../../../src-tauri/src/commands/chat.rs#L209) · [db.rs L1898](../../../src-tauri/src/db.rs#L1898) |
| <a id="br-067"></a>BR-067 | 暂停期间仍允许发送新任务。 | 部分实现 | 能发送，缺少群暂停状态。 [web.rs L508](../../../src-tauri/src/web.rs#L508) |
| <a id="br-068"></a>BR-068 | 新任务默认进入等待队列。 | 实现冲突 | 入队后仍可立即被调度。 [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) |
| <a id="br-069"></a>BR-069 | 提供插队按钮。 | 未实现 | 运行操作未提供插队。 [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) |
| <a id="br-070"></a>BR-070 | 重启后保持暂停及待决事项。 | 实现冲突 | 启动时自动重排未完成任务，未保留待决状态。 [db.rs L427](../../../src-tauri/src/db.rs#L427) · [db.rs L2746](../../../src-tauri/src/db.rs#L2746) |

<a id="b09"></a>

## B09 队列调整

排队 → 插队或编辑 → 完成后恢复

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-071"></a>BR-071 | 手动插队优先于自动返工，二者均不打断当前执行。 | 部分实现 | 普通入队不抢占，缺插队操作。 [scheduler.rs L115](../../../src-tauri/src/scheduler.rs#L115) |
| <a id="br-072"></a>BR-072 | 插队项成为下一项。 | 未实现 | 无手动优先序。 [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
| <a id="br-073"></a>BR-073 | 暂停时插队项立即执行。 | 未实现 | 无暂停期间的单项放行。 [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) |
| <a id="br-074"></a>BR-074 | 暂停中插队成功后保留原失败记录，继续等待决策，不自动重试或放行后续项。 | 未实现 | 未区分插队任务。 [scheduler.rs L567](../../../src-tauri/src/scheduler.rs#L567) |
| <a id="br-075"></a>BR-075 | 支持拖动重排等待项。 | 未实现 | 按创建时间选取。 [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
| <a id="br-076"></a>BR-076 | 可以取消单个等待任务。 | 已实现 | 取消覆盖 queued。 [db.rs L1898](../../../src-tauri/src/db.rs#L1898) · [chat.rs L209](../../../src-tauri/src/commands/chat.rs#L209) |
| <a id="br-077"></a>BR-077 | 支持修改等待任务指令。 | 未实现 | 缺少排队指令更新路径。 [db.rs L1863](../../../src-tauri/src/db.rs#L1863) |
| <a id="br-078"></a>BR-078 | 支持清空等待队列。 | 未实现 | 仅见逐项取消。 [chat.rs L209](../../../src-tauri/src/commands/chat.rs#L209) |

<a id="b10"></a>

## B10 运行控制

执行中 → 观察或干预 → 中断确认

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-079"></a>BR-079 | 支持立即停止当前任务。 | 部分实现 | 有取消信号与进程终止路径，实际停止时限未验证。 [chat.rs L209](../../../src-tauri/src/commands/chat.rs#L209) · [mod.rs L449](../../../src-tauri/src/agents/adapters/mod.rs#L449) |
| <a id="br-080"></a>BR-080 | 可暂停并恢复当前任务。 | 未实现 | 运行控制未提供挂起及恢复。 [scheduler.rs L533](../../../src-tauri/src/scheduler.rs#L533) |
| <a id="br-081"></a>BR-081 | 执行中可以追加指令。 | 未实现 | CLI 标准输入关闭，未见续写通道。 [mod.rs L328](../../../src-tauri/src/agents/adapters/mod.rs#L328) |
| <a id="br-082"></a>BR-082 | 实时显示执行过程及工具日志。 | 部分实现 | 有流式输出，工具细节覆盖依赖适配器。 [scheduler.rs L768](../../../src-tauri/src/scheduler.rs#L768) · [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) |
| <a id="br-083"></a>BR-083 | 用户停止后暂停群队列，等待确认。 | 实现冲突 | 结束后仍触发调度。 [scheduler.rs L567](../../../src-tauri/src/scheduler.rs#L567) · [chat.rs L209](../../../src-tauri/src/commands/chat.rs#L209) |
| <a id="br-084"></a>BR-084 | 异常退出后将任务标为中断。 | 部分实现 | 流式消息有中断处理，运行变回 queued。 [db.rs L418](../../../src-tauri/src/db.rs#L418) · [db.rs L427](../../../src-tauri/src/db.rs#L427) |
| <a id="br-085"></a>BR-085 | 禁止自动重新执行中断任务。 | 实现冲突 | 启动时自动重新排队。 [db.rs L427](../../../src-tauri/src/db.rs#L427) · [db.rs L2746](../../../src-tauri/src/db.rs#L2746) |
| <a id="br-086"></a>BR-086 | 用户决定是否恢复。 | 实现冲突 | 有后台调度及恢复执行测试。 [web.rs L2159](../../../src-tauri/src/web.rs#L2159) · [scheduler.rs L1559](../../../src-tauri/src/scheduler.rs#L1559) |
| <a id="br-087"></a>BR-087 | 无输出超时时提醒用户。 | 未实现 | 执行超时未见静默确认弹窗。 [scheduler.rs L841](../../../src-tauri/src/scheduler.rs#L841) |
| <a id="br-088"></a>BR-088 | 用户选择继续等待或终止。 | 实现冲突 | 超时可直接终止。 [mod.rs L449](../../../src-tauri/src/agents/adapters/mod.rs#L449) · [scheduler.rs L841](../../../src-tauri/src/scheduler.rs#L841) |

<a id="b11"></a>

## B11 任务完成与返工

产出 → 按需审查 → 完成或返工

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-089"></a>BR-089 | 无审查要求时成功即完成。 | 已实现 | 普通成功路径写入完成状态。 [scheduler.rs L1378](../../../src-tauri/src/scheduler.rs#L1378) |
| <a id="br-090"></a>BR-090 | 普通成功任务无需人工验收。 | 已实现 | 正常完成不要求用户确认。 [scheduler.rs L1378](../../../src-tauri/src/scheduler.rs#L1378) |
| <a id="br-091"></a>BR-091 | 可指定其他 Agent 审查。 | 部分实现 | 可解析审查标记，缺少完整规则联动。 [scheduler.rs L1330](../../../src-tauri/src/scheduler.rs#L1330) |
| <a id="br-092"></a>BR-092 | 〔推导〕结构化展示文件、Diff、耗时、Token、测试结果及交付物。 | 部分实现 | 有运行记录，未形成全字段交付结果。 [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) · [db.rs L1720](../../../src-tauri/src/db.rs#L1720) |
| <a id="br-093"></a>BR-093 | 返工基于原任务。 | 部分实现 | 重试保留来源，未见审查意见驱动的完整返工。 [db.rs L1932](../../../src-tauri/src/db.rs#L1932) · [scheduler.rs L1274](../../../src-tauri/src/scheduler.rs#L1274) |
| <a id="br-094"></a>BR-094 | 返工继承原上下文。 | 部分实现 | 引用原输入，重新取群上下文，不能保证原快照。 [scheduler.rs L265](../../../src-tauri/src/scheduler.rs#L265) · [db.rs L1932](../../../src-tauri/src/db.rs#L1932) |
| <a id="br-095"></a>BR-095 | 重试保留历次执行记录及结果。 | 已实现 | 创建新运行，原记录仍可查。 [db.rs L1932](../../../src-tauri/src/db.rs#L1932) · [db.rs L1720](../../../src-tauri/src/db.rs#L1720) |

<a id="b12"></a>

## B12 自动审查

规则命中 → 审查 → 管理员处理 → 超限转人工

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-096"></a>BR-096 | 由配置规则决定是否审查。 | 未实现 | 主要解析输出中的审查请求。 [scheduler.rs L1330](../../../src-tauri/src/scheduler.rs#L1330) |
| <a id="br-097"></a>BR-097 | 匹配规则自动触发审查。 | 未实现 | 无规则匹配触发器。 [scheduler.rs L1342](../../../src-tauri/src/scheduler.rs#L1342) |
| <a id="br-098"></a>BR-098 | 审查失败由管理员 Agent 决策。 | 部分实现 | 有审查结果处理，未统一交由管理员。 [scheduler.rs L1274](../../../src-tauri/src/scheduler.rs#L1274) · [db.rs L2382](../../../src-tauri/src/db.rs#L2382) |
| <a id="br-099"></a>BR-099 | 〔推导〕自动返工最多三次，初次执行不计。 | 未实现 | 失败重试与审查返工未分设计数。 [scheduler.rs L1274](../../../src-tauri/src/scheduler.rs#L1274) · [mod.rs L234](../../../src-tauri/src/routing/mod.rs#L234) |
| <a id="br-100"></a>BR-100 | 达上限后转交用户。 | 未实现 | 未见与三次返工绑定的人工决策。 [db.rs L2382](../../../src-tauri/src/db.rs#L2382) |

<a id="b13"></a>

## B13 项目群规则

创建者配置 → 执行时注入 → 群间隔离

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-101"></a>BR-101 | 只有项目群创建者可改规则。 | 实现冲突 | 群公告写入未校验创建者。 [web.rs L2239](../../../src-tauri/src/web.rs#L2239) · [mod.rs L260](../../../src-tauri/src/commands/mod.rs#L260) |
| <a id="br-102"></a>BR-102 | 管理员 Agent 也不能更改规则。 | 部分实现 | 未见专用 Agent 写入接口，缺创建者约束。 [web.rs L2239](../../../src-tauri/src/web.rs#L2239) |
| <a id="br-103"></a>BR-103 | 结构化规则与自然语言规则并存。 | 部分实现 | 仅见文本公告。 [GroupSettingsView.tsx L80](../../../src/groups/GroupSettingsView.tsx#L80) · [db.rs L1146](../../../src-tauri/src/db.rs#L1146) |
| <a id="br-104"></a>BR-104 | 每次执行都注入规则。 | 部分实现 | 有公告注入，未覆盖结构化规则和全部路径。 [scheduler.rs L441](../../../src-tauri/src/scheduler.rs#L441) · [scheduler.rs L947](../../../src-tauri/src/scheduler.rs#L947) |
| <a id="br-105"></a>BR-105 | Agent 必须遵守规则。 | 部分实现 | 提示约束缺少执行校验。 [scheduler.rs L441](../../../src-tauri/src/scheduler.rs#L441) |
| <a id="br-106"></a>BR-106 | 群规则独立保存。 | 已实现 | 按群写入公告。 [db.rs L1146](../../../src-tauri/src/db.rs#L1146) |
| <a id="br-107"></a>BR-107 | 共享目录的群不能互相污染规则。 | 实现冲突 | 同步到相同工作区规则文件。 [web.rs L2242](../../../src-tauri/src/web.rs#L2242) · [mod.rs L260](../../../src-tauri/src/commands/mod.rs#L260) |

<a id="b14"></a>

## B14 规则冲突与生效时点

冲突确认 → 按优先级取规则 → 返工排队

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-108"></a>BR-108 | 用户指令与群规则冲突时提示并暂停等待用户。 | 未实现 | 未见冲突检查与暂停。 [scheduler.rs L441](../../../src-tauri/src/scheduler.rs#L441) |
| <a id="br-109"></a>BR-109 | 结构化规则优先于自然语言。 | 未实现 | 没有两类规则的优先级解析。 [scheduler.rs L441](../../../src-tauri/src/scheduler.rs#L441) |
| <a id="br-110"></a>BR-110 | 执行中沿用旧规则，排队及新任务用新规则。 | 部分实现 | 执行时读取公告，共享文件仍可能变化。 [scheduler.rs L265](../../../src-tauri/src/scheduler.rs#L265) · [scheduler.rs L441](../../../src-tauri/src/scheduler.rs#L441) |
| <a id="br-111"></a>BR-111 | 不要求规则历史与回滚。 | 已实现 | 当前公告直接覆盖。 [db.rs L1146](../../../src-tauri/src/db.rs#L1146) |
| <a id="br-112"></a>BR-112 | 返工优先排在等待队首，不打断执行。 | 未实现 | 未见返工优先级。 [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
