# B01–B07 桌面启动、建群与首次协作

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b01"></a>

## B01 桌面端首次启动

安装 → 本地管理员 → 环境向导 → 进入引导群或未配置状态

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-001"></a>BR-001 | 桌面端支持 Windows、Linux。 | 部分实现 | 有 Windows NSIS，Linux 交付任务只构建 Web 与 Server。 [pr-stability.yml L98](../../../.github/workflows/pr-stability.yml#L98) · [pr-stability.yml L149](../../../.github/workflows/pr-stability.yml#L149) · [tauri.conf.json L29](../../../src-tauri/tauri.conf.json#L29) |
| <a id="br-002"></a>BR-002 | 首次启动必须创建本地管理员账号。 | 实现冲突 | 桌面入口关闭鉴权，启动直接初始化数据库。 [api.ts L15](../../../src/api.ts#L15) · [lib.rs L74](../../../src-tauri/src/lib.rs#L74) |
| <a id="br-003"></a>BR-003 | 创建管理员后自动进入初始化向导。 | 未实现 | 桌面启动走常规工作台引导，未见首次向导阶段。 [App.tsx L557](../../../src/App.tsx#L557) |
| <a id="br-004"></a>BR-004 | 向导检测本机运行环境和 Agent CLI。 | 部分实现 | 配置中心可检测 CLI、Node 和代理，未串入首次启动。 [AgentConfigView.tsx L154](../../../src/agents/AgentConfigView.tsx#L154) |
| <a id="br-005"></a>BR-005 | 配置完成后自动进入预制默认工作群。 | 部分实现 | 预置系统群存在，未见完成配置后的专门跳转。 [db.rs L441](../../../src-tauri/src/db.rs#L441) · [App.tsx L557](../../../src/App.tsx#L557) |
| <a id="br-006"></a>BR-006 | 用户能在默认群直接开始对话。 | 已实现 | 群消息经成员匹配和发送命令创建，真实模型可用性另验。 [App.tsx L1304](../../../src/App.tsx#L1304) · [chat.rs L43](../../../src-tauri/src/commands/chat.rs#L43) |
| <a id="br-007"></a>BR-007 | 初始化优先自动检测已有环境。 | 部分实现 | 配置页加载时自检，尚无启动顺序约束。 [AgentConfigView.tsx L143](../../../src/agents/AgentConfigView.tsx#L143) |
| <a id="br-008"></a>BR-008 | 未安装 CLI 时提供一键安装。 | 部分实现 | 设置页有安装动作，未形成向导分支。 [AgentConfigView.tsx L218](../../../src/agents/AgentConfigView.tsx#L218) |
| <a id="br-009"></a>BR-009 | 引导用户完成 Agent 登录授权。 | 未实现 | 环境状态和密钥导入未覆盖交互式授权。 [AgentConfigView.tsx L154](../../../src/agents/AgentConfigView.tsx#L154) |
| <a id="br-010"></a>BR-010 | 支持 API Key 配置。 | 部分实现 | 已有配置包与成员密钥输入，初始化路径缺失。 [AgentConfigView.tsx L227](../../../src/agents/AgentConfigView.tsx#L227) · [App.tsx L1871](../../../src/App.tsx#L1871) |
| <a id="br-011"></a>BR-011 | 支持导入已有配置。 | 已实现 | 有导入、安装缺失项和结果反馈。 [AgentConfigView.tsx L227](../../../src/agents/AgentConfigView.tsx#L227) |
| <a id="br-012"></a>BR-012 | 初始化向导每个阶段都可跳过。 | 未实现 | 未见分步状态或跳过操作。创建管理员是向导前置步骤。 [App.tsx L557](../../../src/App.tsx#L557) |
| <a id="br-013"></a>BR-013 | 〔推导〕允许跳过向导，无可用 Agent 时限制群聊。 | 实现冲突 | 群读写入口未统一检查可用成员。仅 ChatBot 见 BR-302。 [App.tsx L557](../../../src/App.tsx#L557) · [web.rs L413](../../../src-tauri/src/web.rs#L413) |

<a id="b02"></a>

## B02 默认引导群

获得可用成员 → 首次对话 → 体验协作 → 创建正式群

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-014"></a>BR-014 | 默认群承担新手教学。 | 实现冲突 | 当前种子群承担项目开发及系统自举职责。 [db.rs L441](../../../src-tauri/src/db.rs#L441) · [db.rs L530](../../../src-tauri/src/db.rs#L530) |
| <a id="br-015"></a>BR-015 | 按初始化检测结果动态创建成员。 | 实现冲突 | 种子群固定写入多个 CLI 成员。 [db.rs L483](../../../src-tauri/src/db.rs#L483) · [AgentConfigView.tsx L154](../../../src/agents/AgentConfigView.tsx#L154) |
| <a id="br-016"></a>BR-016 | 无可用 Agent 时禁止创建项目群。 | 实现冲突 | 两端可在没有就绪 CLI 的情况下建群。 [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) · [web.rs L413](../../../src-tauri/src/web.rs#L413) |
| <a id="br-017"></a>BR-017 | 无可用 Agent 时禁止进入默认群。 | 实现冲突 | 读取群状态不以可用 Agent 为条件。 [mod.rs L90](../../../src-tauri/src/commands/mod.rs#L90) · [db.rs L441](../../../src-tauri/src/db.rs#L441) |
| <a id="br-018"></a>BR-018 | 首次进入自动展示欢迎消息。 | 未实现 | 种子初始化未建立首次欢迎流程。 [db.rs L441](../../../src-tauri/src/db.rs#L441) |
| <a id="br-019"></a>BR-019 | 引导用户完成第一次 @Agent 对话。 | 部分实现 | 能发送提及，缺少教学步骤和完成判定。 [App.tsx L1304](../../../src/App.tsx#L1304) |
| <a id="br-020"></a>BR-020 | 演示多 Agent 协作和委派。 | 未实现 | 已有委派实现，未见引导演示。 [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) |
| <a id="br-021"></a>BR-021 | 引导创建正式项目群。 | 部分实现 | 有创建入口，未与引导完成衔接。 [PreviewWorkbench.tsx L290](../../../src/design/PreviewWorkbench.tsx#L290) |
| <a id="br-022"></a>BR-022 | 禁止删除默认群。 | 已实现 | 系统群删除保护有单测，当前无通用永久删群入口。 [db.rs L624](../../../src-tauri/src/db.rs#L624) · [db.rs L3063](../../../src-tauri/src/db.rs#L3063) |
| <a id="br-023"></a>BR-023 | 禁止归档默认群。 | 实现冲突 | 通用归档更新未排除系统群。 [db.rs L1008](../../../src-tauri/src/db.rs#L1008) · [web.rs L1266](../../../src-tauri/src/web.rs#L1266) |
| <a id="br-024"></a>BR-024 | 禁止用户修改默认群成员。 | 实现冲突 | 锁定特定系统成员，未锁定整个群成员集合。 [db.rs L586](../../../src-tauri/src/db.rs#L586) · [web.rs L873](../../../src-tauri/src/web.rs#L873) |
| <a id="br-025"></a>BR-025 | 默认群不绑定真实本地工作区。 | 实现冲突 | 种子数据绑定固定项目目录。 [db.rs L447](../../../src-tauri/src/db.rs#L447) |

<a id="b03"></a>

## B03 创建项目群

选择真实目录与成员 → 指定管理员 → 空闲待命

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-026"></a>BR-026 | 创建项目群必须选择真实存在的工作目录。 | 已实现 | 项目模式两端都解析并检查目录。Web 路径属于服务器。 [mod.rs L157](../../../src-tauri/src/commands/mod.rs#L157) · [web.rs L424](../../../src-tauri/src/web.rs#L424) |
| <a id="br-027"></a>BR-027 | 允许多个项目群绑定同一目录。 | 已实现 | 创建时以群 ID 区分，未按目录排重。 [mod.rs L166](../../../src-tauri/src/commands/mod.rs#L166) · [web.rs L435](../../../src-tauri/src/web.rs#L435) |
| <a id="br-028"></a>BR-028 | 建群时可手动选择 Agent。 | 部分实现 | 旧界面可选预置角色，默认建群表单未传自选成员。 [App.tsx L2080](../../../src/App.tsx#L2080) · [PreviewWorkbench.tsx L688](../../../src/design/PreviewWorkbench.tsx#L688) |
| <a id="br-029"></a>BR-029 | 支持一键应用预制团队模板。 | 部分实现 | Web 可传若干预置角色，未见跨端整队应用。 [web.rs L447](../../../src-tauri/src/web.rs#L447) · [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) |
| <a id="br-030"></a>BR-030 | 项目群必须有管理员 Agent。 | 实现冲突 | 创建时管理员允许为空。 [web.rs L435](../../../src-tauri/src/web.rs#L435) · [mod.rs L166](../../../src-tauri/src/commands/mod.rs#L166) |
| <a id="br-031"></a>BR-031 | 默认第一个创建的 Agent 担任管理员。 | 实现冲突 | 插入角色或成员不保证设置首位管理员。 [web.rs L447](../../../src-tauri/src/web.rs#L447) · [members.rs L8](../../../src-tauri/src/commands/members.rs#L8) |
| <a id="br-032"></a>BR-032 | 建群后等待用户主动发出需求。 | 已实现 | 建群完成返回群状态。 [web.rs L413](../../../src-tauri/src/web.rs#L413) · [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) |
| <a id="br-033"></a>BR-033 | 〔推导〕建群动作本身不启动 Agent 任务。 | 已实现 | 写入预置成员时未派发任务。 [web.rs L447](../../../src-tauri/src/web.rs#L447) · [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) |

<a id="b04"></a>

## B04 需求接收与派发

用户发送需求 → 选择目标 → 顺序执行或管理员协调

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-034"></a>BR-034 | 未指定目标时默认派发给群管理员。 | 已实现 | 无提及时选择活跃默认响应者，Ask 模式另有门控。 [db.rs L2003](../../../src-tauri/src/db.rs#L2003) · [web.rs L629](../../../src-tauri/src/web.rs#L629) |
| <a id="br-035"></a>BR-035 | 明确指定 Agent 时只派发给指定对象，例如只 @Claude Code 时仅由它执行。 | 已实现 | 按群、活跃状态和提及列表筛选并去重。 [db.rs L1955](../../../src-tauri/src/db.rs#L1955) · [chat.rs L144](../../../src-tauri/src/commands/chat.rs#L144) |
| <a id="br-036"></a>BR-036 | 多个 Agent 按 @ 顺序排队。 | 部分实现 | 解析保序，调度只按创建时间排序，同时间戳缺少顺序保证。 [db.rs L1955](../../../src-tauri/src/db.rs#L1955) · [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
| <a id="br-037"></a>BR-037 | 同一消息产生的多个任务禁止并发。 | 实现冲突 | 同群不同 Agent 可同时占槽。 [scheduler.rs L115](../../../src-tauri/src/scheduler.rs#L115) · [db.rs L386](../../../src-tauri/src/db.rs#L386) |
| <a id="br-038"></a>BR-038 | 管理员自主判断是否拆解任务。 | 部分实现 | 支持按回复提及产生子任务，无显式拆解决策记录。 [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) |
| <a id="br-039"></a>BR-039 | 管理员可以自主委派并汇总结果。 | 部分实现 | 有父子任务与审阅，未见等待全部子任务并汇总的通用闭环。 [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) · [scheduler.rs L1243](../../../src-tauri/src/scheduler.rs#L1243) |

<a id="b05"></a>

## B05 群内队列与上下文

任务排队 → 串行执行 → 失败等待或向下一位传递结果

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-040"></a>BR-040 | 同一项目群同一时间最多一个执行中任务。 | 实现冲突 | 现有单测要求另一 Agent 可并发，默认并发数为 3。 [scheduler.rs L1550](../../../src-tauri/src/scheduler.rs#L1550) · [db.rs L386](../../../src-tauri/src/db.rs#L386) |
| <a id="br-041"></a>BR-041 | 新任务进入群等待队列并依次等待。 | 部分实现 | 有 queued 状态，但空闲 Agent 可以越过运行中任务。 [scheduler.rs L115](../../../src-tauri/src/scheduler.rs#L115) · [db.rs L1863](../../../src-tauri/src/db.rs#L1863) |
| <a id="br-042"></a>BR-042 | 不同项目群可并行执行。 | 已实现 | 调度入口以群 ID 区分占用。 [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) |
| <a id="br-043"></a>BR-043 | 共享工作目录的不同群可并行执行。 | 已实现 | 调度不按目录互斥。服务器目录授权另行生效。 [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) · [mod.rs L166](../../../src-tauri/src/commands/mod.rs#L166) |
| <a id="br-044"></a>BR-044 | 当前普通任务失败后暂停整个队列等待用户决策。 | 实现冲突 | 失败可自动重试或升级，并继续调度。 [scheduler.rs L567](../../../src-tauri/src/scheduler.rs#L567) · [mod.rs L234](../../../src-tauri/src/routing/mod.rs#L234) |
| <a id="br-045"></a>BR-045 | 引用回复、主动委派自动关联上游结果，独立派发只共享用户原文。 | 部分实现 | 按群读取近期消息，未按引用与委派划定对话边界。 [scheduler.rs L296](../../../src-tauri/src/scheduler.rs#L296) · [scheduler.rs L406](../../../src-tauri/src/scheduler.rs#L406) |
| <a id="br-046"></a>BR-046 | 独立对话默认隔离其他 Agent 的执行结果。 | 实现冲突 | 群历史进入提示词，范围宽于对话。 [scheduler.rs L296](../../../src-tauri/src/scheduler.rs#L296) |
| <a id="br-047"></a>BR-047 | 跨对话必须显式交接才能传递结果。 | 实现冲突 | 缺少交接授权条件，群历史已可带入结果。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) · [scheduler.rs L296](../../../src-tauri/src/scheduler.rs#L296) |

<a id="b06"></a>

## B06 对话边界

区分单独派发、引用回复和主动委派

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-048"></a>BR-048 | 同条多 @ 只共享用户原文，传递执行结果须经 A2A 交接。 | 实现冲突 | 独立任务仍从群近期历史构造输入。 [scheduler.rs L296](../../../src-tauri/src/scheduler.rs#L296) · [db.rs L1955](../../../src-tauri/src/db.rs#L1955) |
| <a id="br-049"></a>BR-049 | 连续独立消息只共享用户原文，传递执行结果须经 A2A 交接。 | 实现冲突 | 读取历史时没有对话过滤。 [scheduler.rs L296](../../../src-tauri/src/scheduler.rs#L296) |
| <a id="br-050"></a>BR-050 | 引用 Agent 回复建立上下文关联。 | 部分实现 | 旧输入框拼接引用文本，缺少稳定的引用关系和默认界面对等验证。 [App.tsx L957](../../../src/App.tsx#L957) · [App.tsx L1304](../../../src/App.tsx#L1304) |
| <a id="br-051"></a>BR-051 | Agent 主动委派时关联上游结果。 | 已实现 | 子任务使用上游输出作为根消息并记录父任务。 [scheduler.rs L1477](../../../src-tauri/src/scheduler.rs#L1477) · [scheduler.rs L1482](../../../src-tauri/src/scheduler.rs#L1482) |
| <a id="br-052"></a>BR-052 | 跨对话交接必须发送结构化交接消息。 | 未实现 | 有通用信封，未见业务交接对象。 [a2a.rs L16](../../../src-tauri/src/a2a.rs#L16) · [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) |
| <a id="br-053"></a>BR-053 | 结构化交接经 A2A 协议完成。 | 未实现 | 现有分发面向 Live，未覆盖此交接。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) · [web.rs L2477](../../../src-tauri/src/web.rs#L2477) |

<a id="b07"></a>

## B07 A2A 交接

Agent 判断依赖 → 系统执行交接 → 接收方带结果或提示继续

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-054"></a>BR-054 | Agent 决定是否交接，系统自动执行已决定的交接。 | 部分实现 | 有提及驱动委派，决策字段和自动交接通道缺失。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) · [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) |
| <a id="br-055"></a>BR-055 | 发送方 Agent 生成结构化交接。 | 未实现 | 未见发送方交接产出流程。 [a2a.rs L16](../../../src-tauri/src/a2a.rs#L16) |
| <a id="br-056"></a>BR-056 | 交接必填目标、完成工作、修改路径、技术决策、验证结果、遗留问题和下一步注意事项，不适用填“无”。 | 未实现 | 通用 payload 没有七项校验。 [a2a.rs L16](../../../src-tauri/src/a2a.rs#L16) |
| <a id="br-057"></a>BR-057 | 接收方执行前获得交接内容。 | 未实现 | 没有交接读取和注入步骤。 [scheduler.rs L265](../../../src-tauri/src/scheduler.rs#L265) |
| <a id="br-058"></a>BR-058 | 缺少交接或校验失败时提示“未交接”。发送方判断无需交接也要提示并说明原因。 | 未实现 | 未见缺失提示分支。 [scheduler.rs L265](../../../src-tauri/src/scheduler.rs#L265) |
| <a id="br-059"></a>BR-059 | 未完成交接不阻止后续任务。 | 未实现 | 缺少交接结果分支，不能以当前可执行代替降级验证。 [scheduler.rs L265](../../../src-tauri/src/scheduler.rs#L265) |
| <a id="br-060"></a>BR-060 | 群聊展示可查看的交接卡片。 | 未实现 | 消息投影未见交接类型卡片。 [PreviewWorkbench.tsx L400](../../../src/design/PreviewWorkbench.tsx#L400) |
