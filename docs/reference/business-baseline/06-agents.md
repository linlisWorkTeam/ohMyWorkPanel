# B35–B42 Agent 接入、场景、监控与通知

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b35"></a>

## B35 Agent 生命周期

创建角色 → 独立配置 → 修改或延迟删除

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-276"></a>BR-276 | 同一 CLI 可创建多个 Agent。 | 已实现 | 按成员存储适配器配置。 [members.rs L8](../../../src-tauri/src/commands/members.rs#L8) · [db.rs L669](../../../src-tauri/src/db.rs#L669) |
| <a id="br-277"></a>BR-277 | 各 Agent 角色与会话独立。 | 已实现 | 角色及会话按成员索引。 [db.rs L1808](../../../src-tauri/src/db.rs#L1808) · [db.rs L649](../../../src-tauri/src/db.rs#L649) |
| <a id="br-278"></a>BR-278 | 允许共享登录凭据。 | 已实现 | 可读取本机公共配置。 [agent_config.rs L291](../../../src-tauri/src/agents/agent_config.rs#L291) |
| <a id="br-279"></a>BR-279 | 各自配置名称、头像、角色和系统提示。 | 部分实现 | 有显示名、颜色和角色，独立头像与系统提示不完整。 [db.rs L649](../../../src-tauri/src/db.rs#L649) · [scheduler.rs L660](../../../src-tauri/src/scheduler.rs#L660) |
| <a id="br-280"></a>BR-280 | 独立配置 CLI、模型和推理强度。 | 部分实现 | 有成员级覆盖，推理强度未统一提供。 [agent_config.rs L327](../../../src-tauri/src/agents/agent_config.rs#L327) · [MemberDetail.tsx L150](../../../src/members/MemberDetail.tsx#L150) |
| <a id="br-281"></a>BR-281 | 可分别设置工作目录及工具权限。 | 部分实现 | 有成员目录，缺逐成员工具授权。 [mod.rs L220](../../../src-tauri/src/commands/mod.rs#L220) · [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) |
| <a id="br-282"></a>BR-282 | 修改模型或角色保留会话。 | 部分实现 | 改模型未清会话，角色更新未完整核实。 [db.rs L1025](../../../src-tauri/src/db.rs#L1025) · [db.rs L1808](../../../src-tauri/src/db.rs#L1808) |
| <a id="br-283"></a>BR-283 | 更换 CLI 重建会话。 | 未实现 | 未见切换适配器与会话失效联动。 [db.rs L1067](../../../src-tauri/src/db.rs#L1067) · [db.rs L1808](../../../src-tauri/src/db.rs#L1808) |
| <a id="br-284"></a>BR-284 | 删除成员保留历史消息及运行记录。 | 已实现 | 保留关联数据，带历史引用时可隐藏成员。 [db.rs L1539](../../../src-tauri/src/db.rs#L1539) · [members.rs L225](../../../src-tauri/src/commands/members.rs#L225) |
| <a id="br-285"></a>BR-285 | 移除等待中的任务。 | 部分实现 | 桌面取消等待项，网页失活未同步清理。 [members.rs L219](../../../src-tauri/src/commands/members.rs#L219) · [web.rs L1091](../../../src-tauri/src/web.rs#L1091) |
| <a id="br-286"></a>BR-286 | 有运行中任务时等完成后再实际删除。 | 实现冲突 | 桌面主动取消，网页立即失活。 [members.rs L215](../../../src-tauri/src/commands/members.rs#L215) · [web.rs L1091](../../../src-tauri/src/web.rs#L1091) |

<a id="b36"></a>

## B36 接入与模型

选择受支持接入方式 → 选模型 → 校验可用性

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-287"></a>BR-287 | 支持本地 CLI。 | 已实现 | 适配器和检测入口可定位。 [mod.rs L3](../../../src-tauri/src/agents/adapters/mod.rs#L3) · [AgentConfigView.tsx L53](../../../src/agents/AgentConfigView.tsx#L53) |
| <a id="br-288"></a>BR-288 | 支持 API Key 接入 ChatBot。 | 已实现 | HTTP 对话适配器可用。 [App.tsx L1871](../../../src/App.tsx#L1871) · [chatbot.rs L145](../../../src-tauri/src/agents/adapters/chatbot.rs#L145) |
| <a id="br-289"></a>BR-289 | 不开放远程 Agent 接入。 | 待移除 | 有 Connecter 远程成员配置。 [App.tsx L1803](../../../src/App.tsx#L1803) · [adaptersCatalog.ts L3](../../../src/agents/adaptersCatalog.ts#L3) |
| <a id="br-290"></a>BR-290 | 不开放自定义 CLI 接入。 | 部分实现 | 有清单机制，需区分内置适配与用户扩展入口。 [mod.rs L7](../../../src-tauri/src/agents/adapters/mod.rs#L7) · [adaptersCatalog.ts L20](../../../src/agents/adaptersCatalog.ts#L20) |
| <a id="br-291"></a>BR-291 | 动态获取模型列表。 | 部分实现 | 支持实时覆盖，范围依赖适配器。 [agentModels.ts L53](../../../src/agents/agentModels.ts#L53) |
| <a id="br-292"></a>BR-292 | 动态获取失败时使用内置候选。 | 已实现 | 静态目录可供回退。 [agentModels.ts L1](../../../src/agents/agentModels.ts#L1) · [agentModels.ts L63](../../../src/agents/agentModels.ts#L63) |
| <a id="br-293"></a>BR-293 | 支持手动输入模型名。 | 部分实现 | 自定义机器人可填写，CLI 主要使用候选。 [App.tsx L1864](../../../src/App.tsx#L1864) · [App.tsx L1796](../../../src/App.tsx#L1796) |
| <a id="br-294"></a>BR-294 | 阻止向不可用 Agent 派发新任务。 | 实现冲突 | 选择目标只看成员状态，运行时才检查环境。 [db.rs L1975](../../../src-tauri/src/db.rs#L1975) · [scheduler.rs L495](../../../src-tauri/src/scheduler.rs#L495) |
| <a id="br-295"></a>BR-295 | 〔待定〕模型不可用时不自动换模型。 | 部分实现 | 机器人传入指定模型，各 CLI 的降级行为尚未核实。 [chatbot.rs L54](../../../src-tauri/src/agents/adapters/chatbot.rs#L54) · [scheduler.rs L696](../../../src-tauri/src/scheduler.rs#L696) |

<a id="b37"></a>

## B37 ChatBot 边界

机器人入群 → 对话、建议与审查 → 限制执行能力

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-296"></a>BR-296 | ChatBot 不得担任群管理员。 | 实现冲突 | 默认响应者允许机器人。 [db.rs L1983](../../../src-tauri/src/db.rs#L1983) · [members.rs L278](../../../src-tauri/src/commands/members.rs#L278) |
| <a id="br-297"></a>BR-297 | 支持对话及 @。 | 已实现 | 提及目标可进入 HTTP 对话路径。 [db.rs L1955](../../../src-tauri/src/db.rs#L1955) · [scheduler.rs L635](../../../src-tauri/src/scheduler.rs#L635) |
| <a id="br-298"></a>BR-298 | 〔推导〕可参加 A2A 规划及委派。 | 部分实现 | 有通用提及逻辑，缺业务 A2A。 [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) · [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-299"></a>BR-299 | 可参与审查。 | 部分实现 | 有文本审查机制，机器人审查链路待验证。 [scheduler.rs L1330](../../../src-tauri/src/scheduler.rs#L1330) · [scheduler.rs L635](../../../src-tauri/src/scheduler.rs#L635) |
| <a id="br-300"></a>BR-300 | 支持自定义地址、API Key 和模型。 | 已实现 | 自定义提供方及请求参数齐备。 [App.tsx L1851](../../../src/App.tsx#L1851) · [chatbot.rs L22](../../../src-tauri/src/agents/adapters/chatbot.rs#L22) |
| <a id="br-301"></a>BR-301 | 支持自建 OpenAI 兼容服务。 | 已实现 | 支持兼容地址与对话端点。 [chatbot.rs L134](../../../src-tauri/src/agents/adapters/chatbot.rs#L134) · [chatbot.rs L235](../../../src-tauri/src/agents/adapters/chatbot.rs#L235) |
| <a id="br-302"></a>BR-302 | 仅有 ChatBot 也可进入引导群。 | 未实现 | 缺按实际配置生成引导群的分支。 [db.rs L441](../../../src-tauri/src/db.rs#L441) · [db.rs L483](../../../src-tauri/src/db.rs#L483) |
| <a id="br-303"></a>BR-303 | 仅有 ChatBot 时不能创建项目群。 | 实现冲突 | 未要求可用 CLI 执行者。 [web.rs L413](../../../src-tauri/src/web.rs#L413) · [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) |
| <a id="br-304"></a>BR-304 | 〔推导〕项目信息通过上下文和 A2A 获取，禁止直接读文件。 | 部分实现 | 可用对话上下文，缺专用交接。 [scheduler.rs L679](../../../src-tauri/src/scheduler.rs#L679) · [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-305"></a>BR-305 | 不可直接修改文件。 | 已实现 | 对话路径无文件工具。 [scheduler.rs L635](../../../src-tauri/src/scheduler.rs#L635) · [scheduler.rs L662](../../../src-tauri/src/scheduler.rs#L662) |
| <a id="br-306"></a>BR-306 | 不可执行终端命令。 | 已实现 | HTTP 请求未绑定命令工具。 [scheduler.rs L635](../../../src-tauri/src/scheduler.rs#L635) · [chatbot.rs L162](../../../src-tauri/src/agents/adapters/chatbot.rs#L162) |
| <a id="br-307"></a>BR-307 | 不可执行 Git 操作。 | 已实现 | 对话路径无本机 Git 操作。 [scheduler.rs L635](../../../src-tauri/src/scheduler.rs#L635) |
| <a id="br-308"></a>BR-308 | 可建议 Goal 计划，不可独立负责。 | 部分实现 | 目标驱动要求 agent，未见专门建议流程。 [service.rs L97](../../../src-tauri/src/goals/service.rs#L97) · [scheduler.rs L662](../../../src-tauri/src/scheduler.rs#L662) |

<a id="b38"></a>

## B38 宣传功能范围

从用户工作台收起

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-309"></a>BR-309 | 不保留对外 Self-Marketing 功能。 | 待移除 | 两套界面仍有内容入口和生成操作。 [PreviewWorkbench.tsx L21](../../../src/design/PreviewWorkbench.tsx#L21) · [PreviewPages.tsx L347](../../../src/design/PreviewPages.tsx#L347) · [App.tsx L1493](../../../src/App.tsx#L1493) |

<a id="b39"></a>

## B39 Playground 展示

进入场景 → 观察协作 → 自定义外观

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-310"></a>BR-310 | 保留 Playground。 | 已实现 | 两套界面均有场景。 [PreviewPages.tsx L377](../../../src/design/PreviewPages.tsx#L377) · [App.tsx L1481](../../../src/App.tsx#L1481) |
| <a id="br-311"></a>BR-311 | 支持交互式 Agent 行为。 | 部分实现 | 可点击成员，场景主要只读。 [PreviewPages.tsx L397](../../../src/design/PreviewPages.tsx#L397) · [SceneView.tsx L62](../../../src/scene/SceneView.tsx#L62) |
| <a id="br-312"></a>BR-312 | 区分空闲、思考、工作、排队、暂停和异常。 | 部分实现 | 排队和执行合并显示，缺若干状态。 [sceneModel.ts L138](../../../src/scene/sceneModel.ts#L138) · [PreviewPages.tsx L381](../../../src/design/PreviewPages.tsx#L381) |
| <a id="br-313"></a>BR-313 | 可视化任务委派关系。 | 未实现 | 按成员投影，无委派连线。 [sceneModel.ts L165](../../../src/scene/sceneModel.ts#L165) |
| <a id="br-314"></a>BR-314 | 展示 A2A 交接。 | 未实现 | 场景输入缺少交接事件。 [sceneModel.ts L165](../../../src/scene/sceneModel.ts#L165) |
| <a id="br-315"></a>BR-315 | 展示跨群协作。 | 未实现 | 按每群一个房间展示。 [PreviewPages.tsx L389](../../../src/design/PreviewPages.tsx#L389) |
| <a id="br-316"></a>BR-316 | 展示当前任务和进度。 | 部分实现 | 有工作状态及数量，缺任务细节。 [PreviewPages.tsx L392](../../../src/design/PreviewPages.tsx#L392) |
| <a id="br-317"></a>BR-317 | 用户可自定义角色形象。 | 未实现 | 形象依适配器映射。 [sceneModel.ts L63](../../../src/scene/sceneModel.ts#L63) |
| <a id="br-318"></a>BR-318 | 用户可自定义场景布局。 | 未实现 | 预设布局，无编辑入口。 [sceneModel.ts L103](../../../src/scene/sceneModel.ts#L103) |
| <a id="br-319"></a>BR-319 | 用户可自定义场景主题。 | 部分实现 | 场景跟随全局主题，无专属设置。 [PixelScene.tsx L319](../../../src/scene/PixelScene.tsx#L319) |

<a id="b40"></a>

## B40 Playground 操作

选中成员 → 查看任务 → 直接控制 → 切换项目

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-320"></a>BR-320 | 点击 Agent 查看详情并配置。 | 部分实现 | 有成员选择，配置范围依界面而异。 [PreviewPages.tsx L397](../../../src/design/PreviewPages.tsx#L397) · [MemberDetail.tsx L47](../../../src/members/MemberDetail.tsx#L47) |
| <a id="br-321"></a>BR-321 | 查看当前与历史任务。 | 部分实现 | 使用运行投影，未见场景内完整历史。 [SceneView.tsx L33](../../../src/scene/SceneView.tsx#L33) · [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) |
| <a id="br-322"></a>BR-322 | 查看实时执行过程。 | 部分实现 | 状态随运行变化，缺流式过程面板。 [PreviewPages.tsx L381](../../../src/design/PreviewPages.tsx#L381) · [SceneView.tsx L33](../../../src/scene/SceneView.tsx#L33) |
| <a id="br-323"></a>BR-323 | 场景内直接对话并派发任务。 | 部分实现 | 提供返回协作入口。 [PreviewPages.tsx L390](../../../src/design/PreviewPages.tsx#L390) |
| <a id="br-324"></a>BR-324 | 场景内暂停、恢复或停止。 | 未实现 | 只读场景无任务操作。 [PreviewPages.tsx L414](../../../src/design/PreviewPages.tsx#L414) |
| <a id="br-325"></a>BR-325 | 查看 Token 和工作量统计。 | 未实现 | 只显示成员、工作和审批数。 [PreviewPages.tsx L392](../../../src/design/PreviewPages.tsx#L392) |
| <a id="br-326"></a>BR-326 | 拖拽任务到 Agent 派发。 | 未实现 | 画布仅有点击。 [PixelScene.tsx L349](../../../src/scene/PixelScene.tsx#L349) |
| <a id="br-327"></a>BR-327 | 创建者管理共享布局、角色外观及主题。 | 未实现 | 缺配置存储及权限。 [sceneModel.ts L103](../../../src/scene/sceneModel.ts#L103) |
| <a id="br-328"></a>BR-328 | 全局场景支持多项目切换。 | 部分实现 | 可随当前群变化，缺全局场景视图。 [PreviewPages.tsx L389](../../../src/design/PreviewPages.tsx#L389) · [App.tsx L1481](../../../src/App.tsx#L1481) |

<a id="b41"></a>

## B41 监控和日志

汇集运行数据 → 多维分析 → 告警 → 追溯

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-329"></a>BR-329 | 提供全局监控。 | 部分实现 | 有可观测页面，指标不全。 [ObservabilityPage.tsx L44](../../../src/observability/ObservabilityPage.tsx#L44) · [PreviewPages.tsx L550](../../../src/design/PreviewPages.tsx#L550) |
| <a id="br-330"></a>BR-330 | 汇总 Agent 与任务统计。 | 部分实现 | 有场景汇总及运行清单。 [sceneModel.ts L242](../../../src/scene/sceneModel.ts#L242) · [db.rs L1720](../../../src-tauri/src/db.rs#L1720) |
| <a id="br-331"></a>BR-331 | 展示成功率、失败率和平均耗时。 | 未实现 | 现有指标主要是进程采样。 [ObservabilityPage.tsx L133](../../../src/observability/ObservabilityPage.tsx#L133) |
| <a id="br-332"></a>BR-332 | 统计 Token 和费用。 | 部分实现 | 有 Goal Token 计数，缺统一费用汇总。 [mod.rs L294](../../../src-tauri/src/goals/mod.rs#L294) · [ObservabilityPage.tsx L133](../../../src/observability/ObservabilityPage.tsx#L133) |
| <a id="br-333"></a>BR-333 | 支持全局、用户、群、Agent、模型维度。 | 未实现 | 未见多维聚合。 [ObservabilityPage.tsx L44](../../../src/observability/ObservabilityPage.tsx#L44) |
| <a id="br-334"></a>BR-334 | 支持按任务、Goal、版本统计。 | 部分实现 | 局部数据可见，缺跨实体汇总。 [GoalsPage.tsx L233](../../../src/goals/GoalsPage.tsx#L233) · [workflow.rs L92](../../../src-tauri/src/workflow.rs#L92) |
| <a id="br-335"></a>BR-335 | 支持日、周、月和自定义区间。 | 未实现 | 未见时间范围统计入口。 [ObservabilityPage.tsx L133](../../../src/observability/ObservabilityPage.tsx#L133) |
| <a id="br-336"></a>BR-336 | 监控 CPU、内存、磁盘及网络。 | 部分实现 | 有进程 CPU 和内存采样。 [metrics.rs L19](../../../src-tauri/src/operations/metrics.rs#L19) · [metrics.rs L41](../../../src-tauri/src/operations/metrics.rs#L41) |
| <a id="br-337"></a>BR-337 | 监控 CLI 健康与在线用户。 | 部分实现 | 有环境检测和在线接口，缺统一持续监控。 [AgentConfigView.tsx L53](../../../src/agents/AgentConfigView.tsx#L53) · [web.rs L365](../../../src-tauri/src/web.rs#L365) |
| <a id="br-338"></a>BR-338 | 资源、Token 和费用到达阈值告警。 | 部分实现 | 有资源分级，其他阈值不足。 [metrics.rs L67](../../../src-tauri/src/operations/metrics.rs#L67) |
| <a id="br-339"></a>BR-339 | 监控仅提醒，不自动停止任务。 | 部分实现 | 采样写日志，Goal 另有预算停止行为。 [metrics.rs L98](../../../src-tauri/src/operations/metrics.rs#L98) · [mod.rs L294](../../../src-tauri/src/goals/mod.rs#L294) |
| <a id="br-340"></a>BR-340 | 实时查看、搜索和筛选日志。 | 部分实现 | 有查询、级别及来源筛选，实时全文检索不完整。 [logger.rs L116](../../../src-tauri/src/operations/logger.rs#L116) · [PreviewPages.tsx L558](../../../src/design/PreviewPages.tsx#L558) |
| <a id="br-341"></a>BR-341 | 支持导出和清理日志。 | 部分实现 | 支持清空，未见完整导出。 [LogsPanel.tsx L41](../../../src/observability/LogsPanel.tsx#L41) · [logger.rs L187](../../../src-tauri/src/operations/logger.rs#L187) |
| <a id="br-342"></a>BR-342 | 可追溯单任务执行链。 | 部分实现 | 有运行及事件，缺统一链路视图。 [scheduler.rs L1286](../../../src-tauri/src/scheduler.rs#L1286) · [db.rs L1720](../../../src-tauri/src/db.rs#L1720) |
| <a id="br-343"></a>BR-343 | 〔推导〕敏感信息自动脱敏。 | 部分实现 | 配置包有脱敏，日志写入未见统一处理。 [logger.rs L85](../../../src-tauri/src/operations/logger.rs#L85) · [agent_config.rs L264](../../../src-tauri/src/agents/agent_config.rs#L264) |

<a id="b42"></a>

## B42 通知

业务事件 → 固定渠道提醒 → 跳转或审批

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-344"></a>BR-344 | 应用内通知中心。 | 部分实现 | 有瞬时提示，缺通知列表。 [Toast.tsx L1](../../../src/components/ui/Toast.tsx#L1) · [App.tsx L2124](../../../src/App.tsx#L2124) |
| <a id="br-345"></a>BR-345 | 提供 Windows 和 Linux 系统桌面通知。 | 未实现 | 未见系统通知集成。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) · [Cargo.toml L11](../../../src-tauri/Cargo.toml#L11) |
| <a id="br-346"></a>BR-346 | 支持声音提醒。 | 未实现 | 未见业务通知音效路径。 [App.tsx L2124](../../../src/App.tsx#L2124) |
| <a id="br-347"></a>BR-347 | 〔推导〕固定开启任务完成、失败、超时、待审批、Agent 提问、Goal 完成或停止、版本待验收、资源告警、CLI 登录过期及 @本人。关闭 Wave 完成与跨群请求提醒，不走浏览器原生通知、Webhook 或邮件。 | 部分实现 | 部分事件有状态或提示，缺固定分发矩阵。 [App.tsx L2124](../../../src/App.tsx#L2124) · [db.rs L2382](../../../src-tauri/src/db.rs#L2382) · [metrics.rs L67](../../../src-tauri/src/operations/metrics.rs#L67) |
| <a id="br-348"></a>BR-348 | 〔推导〕不允许用户自定义通知偏好。 | 部分实现 | 设置页无偏好，通知中心尚缺。 [SettingsPage.tsx L30](../../../src/settings/SettingsPage.tsx#L30) |
| <a id="br-349"></a>BR-349 | 点击通知跳到对应业务对象。 | 未实现 | 缺业务目标关联。 [Toast.tsx L1](../../../src/components/ui/Toast.tsx#L1) |
| <a id="br-350"></a>BR-350 | 通知内可直接批准或拒绝。 | 部分实现 | 已有业务审批操作，缺通知入口。 [db.rs L2382](../../../src-tauri/src/db.rs#L2382) · [GoalsPage.tsx L265](../../../src/goals/GoalsPage.tsx#L265) |
| <a id="br-351"></a>BR-351 | 〔推导〕通知内不提供重试。 | 部分实现 | 重试属于任务详情，通知面板尚缺。 [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) |
