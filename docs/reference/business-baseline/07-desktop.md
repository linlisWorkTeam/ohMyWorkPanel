# B43–B47 更新、产品边界与桌面生命周期

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b43"></a>

## B43 桌面更新

启动检查 → 用户确认 → 备份与安装 → 验证或回退

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-352"></a>BR-352 | 启动自动检查更新。 | 已实现 | 会话就绪后延时检查并定期复查。 [App.tsx L236](../../../src/App.tsx#L236) · [update.rs L8](../../../src-tauri/src/commands/update.rs#L8) |
| <a id="br-353"></a>BR-353 | 用户确认后自动下载并安装。 | 部分实现 | 有下载和安装，自动安装仅支持 Windows，默认界面入口需核实。 [App.tsx L285](../../../src/App.tsx#L285) · [App.tsx L2136](../../../src/App.tsx#L2136) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-354"></a>BR-354 | 用户可以拒绝更新。 | 部分实现 | 旧界面有忽略及稍后，默认界面提前返回。 [App.tsx L1283](../../../src/App.tsx#L1283) · [App.tsx L2144](../../../src/App.tsx#L2144) |
| <a id="br-355"></a>BR-355 | 更新保留账号与登录。 | 部分实现 | 复用数据目录，缺跨版本登录验证。 [lib.rs L74](../../../src-tauri/src/lib.rs#L74) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-356"></a>BR-356 | 保留 Agent 配置及 CLI 会话。 | 部分实现 | 有持久化，未见升级后验证。 [db.rs L1808](../../../src-tauri/src/db.rs#L1808) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-357"></a>BR-357 | 保留群、聊天和任务。 | 部分实现 | 已有数据库初始化，缺升级前后核验。 [db.rs L239](../../../src-tauri/src/db.rs#L239) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-358"></a>BR-358 | 保留 Goal、版本、Roadmap 及 Wave。 | 部分实现 | 有持久化，未见安装后完整性检查。 [workflow.rs L11](../../../src-tauri/src/workflow.rs#L11) · [store.rs L200](../../../src-tauri/src/goals/store.rs#L200) |
| <a id="br-359"></a>BR-359 | 保留记忆、设置和个性化数据。 | 部分实现 | 存在多种存储，缺升级核验。 [memory.rs L52](../../../src-tauri/src/memory.rs#L52) · [theme.tsx L95](../../../src/theme.tsx#L95) |
| <a id="br-360"></a>BR-360 | 如存在活动任务，先征得用户同意终止再更新。 | 实现冲突 | 更新启动未见活动任务确认。 [App.tsx L280](../../../src/App.tsx#L280) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-361"></a>BR-361 | 更新前备份数据库及配置。 | 未实现 | 下载后交安装器，缺备份步骤。 [App.tsx L285](../../../src/App.tsx#L285) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-362"></a>BR-362 | 安装失败自动回滚软件和数据。 | 未实现 | 启动独立安装器后退出，未见失败恢复机制。 [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |

<a id="b44"></a>

## B44 备份与迁移边界

仅保留升级内部保护

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-363"></a>BR-363 | 〔推导〕不提供用户手动整机备份。 | 已实现 | 有 Agent 配置导出，未见全量备份入口。 [PreviewPages.tsx L590](../../../src/design/PreviewPages.tsx#L590) · [AgentConfigView.tsx L117](../../../src/agents/AgentConfigView.tsx#L117) |
| <a id="br-364"></a>BR-364 | 〔推导〕不支持定时备份。 | 已实现 | 启动路径未见备份计划。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) |
| <a id="br-365"></a>BR-365 | 〔推导〕不开放手动恢复。 | 已实现 | 设置未见整库恢复。 [PreviewPages.tsx L590](../../../src/design/PreviewPages.tsx#L590) |
| <a id="br-366"></a>BR-366 | 〔推导〕不提供跨设备、跨平台全量迁移。 | 已实现 | 局部配置导入不属于整机迁移。 [AgentConfigView.tsx L104](../../../src/agents/AgentConfigView.tsx#L104) |
| <a id="br-367"></a>BR-367 | 更新内部仍需备份和回滚。 | 未实现 | 缺 B43 的恢复流程。 [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |

<a id="b45"></a>

## B45 扩展与语音边界

收起未成熟的对外入口

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-368"></a>BR-368 | 隐藏扩展中心。 | 待移除 | 工作台仍有扩展页。 [PreviewWorkbench.tsx L23](../../../src/design/PreviewWorkbench.tsx#L23) · [App.tsx L1457](../../../src/App.tsx#L1457) |
| <a id="br-369"></a>BR-369 | 不向用户开放第三方扩展安装、管理。 | 待移除 | 现有扩展开关仍可操作，未确认第三方安装能力。 [PreviewPages.tsx L454](../../../src/design/PreviewPages.tsx#L454) · [web.rs L3192](../../../src-tauri/src/web.rs#L3192) |
| <a id="br-370"></a>BR-370 | 不对外提供 Live 语音。 | 待移除 | 旧界面仍有语音处理。 [liveVoice.ts L158](../../../src/extensions/liveVoice.ts#L158) · [App.tsx L1040](../../../src/App.tsx#L1040) |
| <a id="br-371"></a>BR-371 | 不对外提供多 Agent 语音会议。 | 待移除 | 需核对并收起 PanelLive 入口，未认定会议已完整实现。 [web.rs L3196](../../../src-tauri/src/web.rs#L3196) · [App.tsx L1457](../../../src/App.tsx#L1457) |
| <a id="br-372"></a>BR-372 | 〔推导〕不暴露插件控制，保留内部机制。 | 待移除 | 前台仍展示扩展管理，内核独立存在。 [PreviewPages.tsx L421](../../../src/design/PreviewPages.tsx#L421) · [lib.rs L34](../../../src-tauri/src/lib.rs#L34) |

<a id="b46"></a>

## B46 外观与交互

设置偏好 → 跨设备使用 → 首次关闭

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-373"></a>BR-373 | 主题仅浅色、深色、跟随系统。 | 实现冲突 | 默认界面有深浅两种，旧界面七套，缺跟随系统。 [PreviewPages.tsx L595](../../../src/design/PreviewPages.tsx#L595) · [theme.tsx L20](../../../src/theme.tsx#L20) |
| <a id="br-374"></a>BR-374 | 可调整字体大小。 | 未实现 | 未见字号设置。 [PreviewPages.tsx L590](../../../src/design/PreviewPages.tsx#L590) |
| <a id="br-375"></a>BR-375 | 可调整界面密度。 | 未实现 | 未见密度设置。 [PreviewPages.tsx L590](../../../src/design/PreviewPages.tsx#L590) |
| <a id="br-376"></a>BR-376 | 可调节侧栏宽度。 | 部分实现 | 旧界面支持拖动，默认界面未见同等能力。 [useAppFrame.ts L86](../../../src/components/ui/useAppFrame.ts#L86) · [useAppFrame.ts L98](../../../src/components/ui/useAppFrame.ts#L98) |
| <a id="br-377"></a>BR-377 | 可折叠侧栏。 | 部分实现 | 有旧界面折叠和窄屏收起。 [useAppFrame.ts L75](../../../src/components/ui/useAppFrame.ts#L75) · [PreviewWorkbench.tsx L213](../../../src/design/PreviewWorkbench.tsx#L213) |
| <a id="br-378"></a>BR-378 | 可配置发送快捷键。 | 部分实现 | 旧设置可切换，默认界面固定 Enter。 [SettingsPage.tsx L38](../../../src/settings/SettingsPage.tsx#L38) · [PreviewWorkbench.tsx L451](../../../src/design/PreviewWorkbench.tsx#L451) |
| <a id="br-379"></a>BR-379 | 支持 Markdown 与代码高亮。 | 部分实现 | 轻量渲染处理代码块，未确认全界面语法高亮。 [markdownLite.ts L23](../../../src/chat/markdownLite.ts#L23) · [PreviewWorkbench.tsx L400](../../../src/design/PreviewWorkbench.tsx#L400) |
| <a id="br-380"></a>BR-380 | 思考过程默认折叠。 | 部分实现 | 有折叠外观，展开交互待核。 [PreviewWorkbench.tsx L392](../../../src/design/PreviewWorkbench.tsx#L392) |
| <a id="br-381"></a>BR-381 | 手机和平板可完整使用网页。 | 部分实现 | 有响应式分支，未逐端验证功能完整性。 [PreviewWorkbench.tsx L237](../../../src/design/PreviewWorkbench.tsx#L237) |
| <a id="br-382"></a>BR-382 | 〔待定〕网页与桌面业务能力对等。 | 部分实现 | 共用界面，鉴权及平台能力有差异，范围见审查。 [api.ts L15](../../../src/api.ts#L15) · [update.rs L187](../../../src-tauri/src/commands/update.rs#L187) |
| <a id="br-383"></a>BR-383 | 首次关闭询问退出或最小化到托盘。 | 未实现 | 未见关闭拦截与托盘处理。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) |
| <a id="br-384"></a>BR-384 | 记住用户的关闭选择。 | 未实现 | 未见偏好及启动读取。 [PreviewPages.tsx L590](../../../src/design/PreviewPages.tsx#L590) · [lib.rs L66](../../../src-tauri/src/lib.rs#L66) |

<a id="b47"></a>

## B47 后台与退出

收到关闭请求 → 托盘运行或确认退出 → 再次启动

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-385"></a>BR-385 | 最小化到托盘后任务与队列继续。 | 未实现 | 未见托盘驻留。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) |
| <a id="br-386"></a>BR-386 | Goal、Roadmap 和 Wave 在托盘继续推进。 | 未实现 | 有后台逻辑，缺托盘生命周期保证。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) · [autopilot_loop.rs L42](../../../src-tauri/src/goals/autopilot_loop.rs#L42) |
| <a id="br-387"></a>BR-387 | 托盘下 A2A、通知和监控继续。 | 未实现 | 未见统一驻留支持。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) · [metrics.rs L98](../../../src-tauri/src/operations/metrics.rs#L98) |
| <a id="br-388"></a>BR-388 | 真正退出时有运行中任务必须确认。 | 未实现 | 未见退出前检查。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) |
| <a id="br-389"></a>BR-389 | 确认后终止运行中的任务。 | 未实现 | 缺退出清理及终态记录，重启可能重排。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) · [db.rs L427](../../../src-tauri/src/db.rs#L427) |
| <a id="br-390"></a>BR-390 | 支持开机自启，默认关闭。 | 未实现 | 未见可选自启注册。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) · [Cargo.toml L11](../../../src-tauri/Cargo.toml#L11) |
| <a id="br-391"></a>BR-391 | 桌面只允许一个实例。 | 未实现 | 未见单实例控制。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) · [Cargo.toml L11](../../../src-tauri/Cargo.toml#L11) |
| <a id="br-392"></a>BR-392 | 重复启动聚焦已有窗口。 | 未实现 | 未见二次启动事件与聚焦处理。 [lib.rs L66](../../../src-tauri/src/lib.rs#L66) |
