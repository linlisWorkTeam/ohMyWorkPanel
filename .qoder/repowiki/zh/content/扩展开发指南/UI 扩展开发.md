# UI 扩展开发

<cite>
**本文引用的文件**   
- [EXTENSION_GUIDE.md](file://docs/extensions/EXTENSION_GUIDE.md)
- [extensions.ts](file://src/extensions/extensions.ts)
- [ExtensionPanel.tsx](file://src/extensions/ExtensionPanel.tsx)
- [LivePanel.tsx](file://src/extensions/LivePanel.tsx)
- [liveBridge.ts](file://src/extensions/liveBridge.ts)
- [types.ts](file://src/types.ts)
- [api.ts](file://src/api.ts)
- [stubs/tauri-event.ts](file://src/stubs/tauri-event.ts)
- [realtimeWs.ts](file://src/observability/realtimeWs.ts)
- [chatEventBridge.ts](file://src/chat/chatEventBridge.ts)
- [eventRouting.ts](file://src/chat/eventRouting.ts)
- [App.tsx](file://src/App.tsx)
- [spec.md](file://openspec/specs/extensions/spec.md)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与可靠性](#性能与可靠性)
8. [故障排查](#故障排查)
9. [结论](#结论)
10. [附录：扩展示例清单](#附录扩展示例清单)

## 引言
本指南面向需要为 LinlisWorkPanel 添加自定义界面和功能的开发者。平台采用“发现 + 同源反代 + iframe 页签”的扩展模型，业务逻辑留在扩展仓库中；宿主负责扩展发现、健康检查、路由与权限校验，并通过统一的 API 暴露给前端。实时通信通过 WebSocket 事件桥接入聊天状态，扩展可通过 postMessage 与宿主进行轻量交互。

## 项目结构
扩展相关的前端代码集中在 `src/extensions`，类型定义在 `src/types.ts`，API 调用统一通过 `src/api.ts`（桌面 Tauri）或 `src/api-web.ts`（Web）暴露。后端规范由 OpenSpec 文档描述，扩展发现、清单契约、同源反代、可见性过滤等约束在该规范中明确。

```mermaid
graph TB
subgraph "宿主前端"
App["App.tsx<br/>右侧标签与扩展面板集成"]
ExtPanel["ExtensionPanel.tsx<br/>通用 iframe 壳"]
LivePanel["LivePanel.tsx<br/>PanelLive 专用壳"]
ExtUtil["extensions.ts<br/>URL / 路由 / 可见性工具"]
LiveBridge["liveBridge.ts<br/>postMessage 协议与消息投影"]
Types["types.ts<br/>ExtensionStatus / ExtensionTab"]
Api["api.ts<br/>Tauri invoke 封装"]
end
subgraph "实时通信层"
TauriStub["stubs/tauri-event.ts<br/>WebSocket 共享连接"]
Realtime["realtimeWs.ts<br/>心跳 / 重连 / 忽略规则"]
Bridge["chatEventBridge.ts<br/>事件桥"]
Router["eventRouting.ts<br/>事件分类路由"]
end
App --> ExtPanel
App --> LivePanel
ExtPanel --> ExtUtil
LivePanel --> ExtUtil
LivePanel --> LiveBridge
ExtPanel --> Types
LivePanel --> Types
App --> Api
TauriStub --> Bridge
Bridge --> Router
Realtime --> TauriStub
```

**图表来源**
- [App.tsx:1131-1160](file://src/App.tsx#L1131-L1160)
- [ExtensionPanel.tsx:1-84](file://src/extensions/ExtensionPanel.tsx#L1-L84)
- [LivePanel.tsx:1-148](file://src/extensions/LivePanel.tsx#L1-L148)
- [extensions.ts:1-68](file://src/extensions/extensions.ts#L1-L68)
- [liveBridge.ts:1-69](file://src/extensions/liveBridge.ts#L1-L69)
- [types.ts:226-247](file://src/types.ts#L226-L247)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [stubs/tauri-event.ts:1-199](file://src/stubs/tauri-event.ts#L1-L199)
- [realtimeWs.ts:1-42](file://src/observability/realtimeWs.ts#L1-L42)
- [chatEventBridge.ts:1-37](file://src/chat/chatEventBridge.ts#L1-L37)
- [eventRouting.ts:1-35](file://src/chat/eventRouting.ts#L1-L35)

**章节来源**
- [EXTENSION_GUIDE.md:1-56](file://docs/extensions/EXTENSION_GUIDE.md#L1-L56)
- [spec.md:1-84](file://openspec/specs/extensions/spec.md#L1-L84)

## 核心组件
- **ExtensionPanel**：通用扩展 iframe 容器。根据扩展是否启用、是否健康、是否可计算 entry URL 渲染提示或直接嵌入 iframe。对 PanelLive 特殊处理，走 LivePanel 分支。
- **LivePanel**：PanelLive 专用壳，负责向 iframe 同步聊天历史、接收用户语音转写文本、调用宿主发送消息，并在 Agent/Chatbot 回复后触发 TTS。
- **extensions.ts**：提供扩展入口 URL 构造、主视图 key 生成、解析、按群类型过滤 tab、收集可渲染 tab 列表等工具函数。
- **liveBridge.ts**：定义 postMessage 协议常量、将 Message/Members 投影为 LiveChatLine、选择默认响应者、构建 @mention 消息、拼接 groupId 到 Live URL。
- **types.ts**：定义 ExtensionStatus、ExtensionTab、Group、Member、Message、ChatEvent 等关键类型，是扩展契约的基础。
- **api.ts**：桌面模式下的 Tauri invoke 封装；扩展管理相关方法在桌面模式下不可用，会抛出错误提示。
- **stubs/tauri-event.ts**：Web 构建下基于 WebSocket 的事件订阅实现，负责连接、心跳、重连、事件分发。
- **realtimeWs.ts**：心跳 kind、重连 kind、忽略规则、重连延迟策略等公共常量与工具。
- **chatEventBridge.ts** 与 **eventRouting.ts**：把 WS 事件标准化并路由到 presence/delta/run/resync/refresh 等动作。

**章节来源**
- [ExtensionPanel.tsx:1-84](file://src/extensions/ExtensionPanel.tsx#L1-L84)
- [LivePanel.tsx:1-148](file://src/extensions/LivePanel.tsx#L1-L148)
- [extensions.ts:1-68](file://src/extensions/extensions.ts#L1-L68)
- [liveBridge.ts:1-69](file://src/extensions/liveBridge.ts#L1-L69)
- [types.ts:112-199](file://src/types.ts#L112-L199)
- [types.ts:226-247](file://src/types.ts#L226-L247)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [stubs/tauri-event.ts:1-199](file://src/stubs/tauri-event.ts#L1-L199)
- [realtimeWs.ts:1-42](file://src/observability/realtimeWs.ts#L1-L42)
- [chatEventBridge.ts:1-37](file://src/chat/chatEventBridge.ts#L1-L37)
- [eventRouting.ts:1-35](file://src/chat/eventRouting.ts#L1-L35)

## 架构总览
扩展在前端的呈现路径如下：
1. App 从当前群信息推导 groupKind，并调用 collectExtensionTabViews 收集所有可用扩展 tab。
2. 每个 tab 被注册为右侧标签，点击后渲染 ExtensionPanel。
3. ExtensionPanel 判断是否为 PanelLive 的 live tab；若是则使用 LivePanel，否则渲染通用 iframe。
4. 通用 iframe 的 src 由 extensionEntryUrl 计算，自动附加 groupId 查询参数。
5. LivePanel 额外维护 postMessage 通道：初始化时发送 chatSync，收到 ready 后再次同步；用户输入通过 api.sendMessage 写入宿主聊天。
6. 宿主侧通过同源代理 `/api/extensions/{extId}/{*path}` 访问扩展服务，禁止浏览器直连扩展端口。

```mermaid
sequenceDiagram
participant User as "用户"
participant App as "App.tsx"
participant Panel as "ExtensionPanel.tsx"
participant Live as "LivePanel.tsx"
participant Bridge as "liveBridge.ts"
participant Api as "api.ts"
participant Host as "宿主同源代理"
participant Ext as "扩展服务"
User->>App : 打开扩展页签
App->>App : collectExtensionTabViews()
App->>Panel : 渲染 ExtensionPanel
alt 是 PanelLive 的 live tab
Panel->>Live : 切换 LivePanel
Live->>Ext : 加载 iframe(src=liveEntryUrl+groupId)
Live->>Bridge : projectLiveChatLines()
Live->>Ext : postMessage(chatSync)
Ext-->>Live : postMessage(ready/user_text)
Live->>Api : sendMessage(groupId, sender, content, mentions)
else 普通扩展
Panel->>Ext : 加载 iframe(src=extensionEntryUrl+groupId)
end
Note over Host,Ext : 所有扩展资源经 /api/extensions/{extId}/... 同源反代
```

**图表来源**
- [App.tsx:1131-1160](file://src/App.tsx#L1131-L1160)
- [extensions.ts:24-32](file://src/extensions/extensions.ts#L24-L32)
- [ExtensionPanel.tsx:16-84](file://src/extensions/ExtensionPanel.tsx#L16-L84)
- [LivePanel.tsx:41-88](file://src/extensions/LivePanel.tsx#L41-L88)
- [liveBridge.ts:22-41](file://src/extensions/liveBridge.ts#L22-L41)
- [api.ts:75-76](file://src/api.ts#L75-L76)

## 详细组件分析

### 页面扩展：iframe 嵌入、路由管理与状态同步
- **iframe 嵌入**：ExtensionPanel 在扩展启用且健康时渲染 iframe，并允许 microphone 与 autoplay。若未启用或未就绪，显示引导文案并提供打开设置的入口。
- **路由管理**：
  - 扩展 tab 的 entry 通过 extensionEntryUrl 规范化为绝对路径，并拼接 baseUrl。
  - LivePanel 使用 liveEntryUrl 获取 PanelLive 的入口，并通过 appendGroupIdToLiveUrl 追加 groupId。
  - 主视图键 extMainViewKey 以 `ext:{extId}:{tabId}` 形式标识扩展页签，parseExtMainView 用于恢复当前激活扩展。
- **状态同步**：
  - LivePanel 在 iframe 加载完成后主动发送 chatSync，包含最近消息投影。
  - 当收到 ready 时再次同步，确保 iframe 内部状态与宿主一致。
  - 用户输入 user_text 时，LivePanel 构建 @mention 消息并通过 api.sendMessage 写入宿主聊天。

```mermaid
flowchart TD
Start(["进入扩展页签"]) --> CheckEnabled{"扩展已启用?"}
CheckEnabled --> |否| ShowDisabled["显示未启用提示"]
CheckEnabled --> |是| CheckHealthy{"扩展健康?"}
CheckHealthy --> |否| ShowUnhealthy["显示未就绪提示"]
CheckHealthy --> |是| BuildUrl["计算 entryUrl 并追加 groupId"]
BuildUrl --> RenderIframe["渲染 iframe"]
RenderIframe --> LiveCheck{"是否 PanelLive live tab?"}
LiveCheck --> |是| InitLive["初始化 LivePanel 同步流程"]
LiveCheck --> |否| Idle["等待扩展内部交互"]
InitLive --> PostSync["postMessage(chatSync)"]
PostSync --> WaitReady["监听 ready/user_text"]
WaitReady --> SendMsg{"收到 user_text?"}
SendMsg --> |是| CallApi["api.sendMessage(...)"]
SendMsg --> |否| Continue["继续同步与 TTS"]
```

**图表来源**
- [ExtensionPanel.tsx:41-84](file://src/extensions/ExtensionPanel.tsx#L41-L84)
- [extensions.ts:17-32](file://src/extensions/extensions.ts#L17-L32)
- [LivePanel.tsx:41-88](file://src/extensions/LivePanel.tsx#L41-L88)
- [liveBridge.ts:64-68](file://src/extensions/liveBridge.ts#L64-L68)

**章节来源**
- [ExtensionPanel.tsx:16-84](file://src/extensions/ExtensionPanel.tsx#L16-L84)
- [extensions.ts:17-44](file://src/extensions/extensions.ts#L17-L44)
- [LivePanel.tsx:37-88](file://src/extensions/LivePanel.tsx#L37-L88)
- [liveBridge.ts:22-68](file://src/extensions/liveBridge.ts#L22-L68)

### 组件集成：UI 组件库、主题定制与响应式设计
- **UI 组件库**：宿主使用自研 UI 组件（如 Button、Modal、PageLayout 等），扩展应遵循宿主的视觉风格，避免引入冲突样式。
- **主题定制**：宿主通过 tokens.css 与 theme.tsx 管理主题变量；扩展建议复用宿主 CSS 类名与语义化 class，减少主题漂移。
- **响应式设计**：扩展 iframe 内建议使用相对单位与媒体查询，避免固定宽高导致在小屏或 docked 模式下溢出。

[本节为概念性说明，不直接分析具体文件]

### 实时通信：WebSocket 连接、事件处理与数据同步
- **WebSocket 连接**：stubs/tauri-event.ts 在 Web 构建下建立共享 WebSocket，维护心跳、重连、可见性变化时的重连与全量刷新提示。
- **事件处理**：realtimeWs.ts 定义心跳与重连 kind，isIgnorableWsKind 排除 live_event 与 heartbeat；shouldResyncAfterWsEvent 在 ws_reconnected 后触发全量重放。
- **数据同步**：chatEventBridge.ts 将 WS 事件标准化并交给 eventRouting.ts 分类；presence、orchestration、delta、run、resync、refresh 分别对应在线状态、编排状态、消息增量、运行状态、重连恢复与整体刷新。

```mermaid
sequenceDiagram
participant Server as "服务端"
participant WS as "stubs/tauri-event.ts"
participant Bridge as "chatEventBridge.ts"
participant Router as "eventRouting.ts"
participant State as "宿主状态"
Server-->>WS : JSON 事件(kind, groupId, messageId, delta, status...)
WS->>WS : normalizePayload()
WS->>Router : dispatch("chat-event", payload)
Router->>Bridge : routeChatEvent()
alt presence
Bridge->>State : setOnline()
else message_delta
Bridge->>State : applyMessageDelta()
else run_status
Bridge->>State : applyRunStatus()
else resync
Bridge->>State : resync()
else refresh
Bridge->>State : refresh()
end
```

**图表来源**
- [stubs/tauri-event.ts:91-199](file://src/stubs/tauri-event.ts#L91-L199)
- [realtimeWs.ts:24-32](file://src/observability/realtimeWs.ts#L24-L32)
- [chatEventBridge.ts:28-37](file://src/chat/chatEventBridge.ts#L28-L37)
- [eventRouting.ts:26-35](file://src/chat/eventRouting.ts#L26-L35)

**章节来源**
- [stubs/tauri-event.ts:1-199](file://src/stubs/tauri-event.ts#L1-L199)
- [realtimeWs.ts:1-42](file://src/observability/realtimeWs.ts#L1-L42)
- [chatEventBridge.ts:1-37](file://src/chat/chatEventBridge.ts#L1-L37)
- [eventRouting.ts:1-35](file://src/chat/eventRouting.ts#L1-L35)

### 与宿主交互：API 调用、权限验证与安全考虑
- **API 调用**：LivePanel 通过 api.sendMessage 将用户输入写入宿主聊天；扩展管理相关 API（listGroupExtensions、setExtensionEnabled、setPanelliveEnabled、dispatchA2a）在桌面模式下不可用，会抛出错误。
- **权限验证**：桌面模式不需要 JWT 登录；Web 模式通过 token 鉴权，WebSocket 连接携带 token。
- **安全考虑**：
  - 扩展 UI 必须通过宿主同源代理访问，禁止浏览器直连 127.0.0.1:<port>。
  - A2A skill 需声明并在宿主侧校验；未声明 skill 的请求将被拒绝。
  - 扩展进程外运行，宿主仅做发现、开关、健康检查与反代，不注入业务逻辑。

**章节来源**
- [api.ts:14-19](file://src/api.ts#L14-L19)
- [api.ts:75-76](file://src/api.ts#L75-L76)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [EXTENSION_GUIDE.md:24-41](file://docs/extensions/EXTENSION_GUIDE.md#L24-L41)
- [spec.md:45-60](file://openspec/specs/extensions/spec.md#L45-L60)

## 依赖关系分析
扩展相关模块之间的耦合关系如下：
- App 依赖 extensions.ts 收集 tab 并渲染 ExtensionPanel/LivePanel。
- ExtensionPanel 依赖 types.ts 的类型与 extensions.ts 的 URL 工具。
- LivePanel 依赖 liveBridge.ts 的协议与消息投影，以及 api.ts 的消息发送。
- 实时通信层独立于扩展，但 LivePanel 的用户输入最终通过宿主聊天状态与 WS 事件联动。

```mermaid
graph LR
App["App.tsx"] --> ExtUtil["extensions.ts"]
App --> ExtPanel["ExtensionPanel.tsx"]
App --> LivePanel["LivePanel.tsx"]
ExtPanel --> Types["types.ts"]
ExtPanel --> ExtUtil
LivePanel --> Types
LivePanel --> LiveBridge["liveBridge.ts"]
LivePanel --> Api["api.ts"]
TauriStub["stubs/tauri-event.ts"] --> Bridge["chatEventBridge.ts"]
Bridge --> Router["eventRouting.ts"]
Realtime["realtimeWs.ts"] --> TauriStub
```

**图表来源**
- [App.tsx:1131-1160](file://src/App.tsx#L1131-L1160)
- [extensions.ts:1-68](file://src/extensions/extensions.ts#L1-L68)
- [ExtensionPanel.tsx:1-84](file://src/extensions/ExtensionPanel.tsx#L1-L84)
- [LivePanel.tsx:1-148](file://src/extensions/LivePanel.tsx#L1-L148)
- [liveBridge.ts:1-69](file://src/extensions/liveBridge.ts#L1-L69)
- [types.ts:226-247](file://src/types.ts#L226-L247)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [stubs/tauri-event.ts:1-199](file://src/stubs/tauri-event.ts#L1-L199)
- [chatEventBridge.ts:1-37](file://src/chat/chatEventBridge.ts#L1-L37)
- [eventRouting.ts:1-35](file://src/chat/eventRouting.ts#L1-L35)
- [realtimeWs.ts:1-42](file://src/observability/realtimeWs.ts#L1-L42)

**章节来源**
- [App.tsx:1131-1160](file://src/App.tsx#L1131-L1160)
- [extensions.ts:1-68](file://src/extensions/extensions.ts#L1-L68)
- [ExtensionPanel.tsx:1-84](file://src/extensions/ExtensionPanel.tsx#L1-L84)
- [LivePanel.tsx:1-148](file://src/extensions/LivePanel.tsx#L1-L148)
- [liveBridge.ts:1-69](file://src/extensions/liveBridge.ts#L1-L69)
- [types.ts:226-247](file://src/types.ts#L226-L247)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [stubs/tauri-event.ts:1-199](file://src/stubs/tauri-event.ts#L1-L199)
- [chatEventBridge.ts:1-37](file://src/chat/chatEventBridge.ts#L1-L37)
- [eventRouting.ts:1-35](file://src/chat/eventRouting.ts#L1-L35)
- [realtimeWs.ts:1-42](file://src/observability/realtimeWs.ts#L1-L42)

## 性能与可靠性
- **扩展健康检查**：扩展启用前需 health 成功，否则前端显示未就绪；健康失败时不应直连扩展端口。
- **WS 重连与心跳**：客户端每 20 秒发送心跳；断线后指数退避重连，最大 30 秒；ws_reconnected 后触发全量重放，避免丢帧。
- **消息增量与覆盖**：message_delta 支持 replace=true 覆盖 channel 文本；未知事件忽略并可诊断，避免状态污染。
- **幂等性**：禁止自动重试非幂等写操作；网络中断先读回匹配资源，缺少服务端幂等键时不承诺恰好一次。

**章节来源**
- [EXTENSION_GUIDE.md:24-41](file://docs/extensions/EXTENSION_GUIDE.md#L24-L41)
- [realtimeWs.ts:8-10](file://src/observability/realtimeWs.ts#L8-L10)
- [realtimeWs.ts:34-41](file://src/observability/realtimeWs.ts#L34-L41)
- [stubs/tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)
- [stubs/tauri-event.ts:166-199](file://src/stubs/tauri-event.ts#L166-L199)

## 故障排查
- **扩展未启用**：ExtensionPanel 显示“未启用”，引导打开设置；确认后端已启用扩展且 health 通过。
- **扩展未就绪**：ExtensionPanel 显示“未就绪”，可能因扩展服务未启动或 healthPath 失败；检查扩展进程与端口。
- **Live 无法发送消息**：LivePanel 要求当前账号绑定群成员且 senderMemberId 存在；否则报错提示。
- **WS 无事件**：检查 token 是否正确、WebSocket 是否连接成功、是否被 isIgnorableWsKind 忽略；关注 ws_reconnected 后的全量刷新。
- **A2A 请求被拒**：确认扩展 manifest 中 a2aSkills 已声明所需 skill；未声明会被宿主拒绝。

**章节来源**
- [ExtensionPanel.tsx:41-71](file://src/extensions/ExtensionPanel.tsx#L41-L71)
- [LivePanel.tsx:69-83](file://src/extensions/LivePanel.tsx#L69-L83)
- [stubs/tauri-event.ts:185-199](file://src/stubs/tauri-event.ts#L185-L199)
- [realtimeWs.ts:24-28](file://src/observability/realtimeWs.ts#L24-L28)
- [EXTENSION_GUIDE.md:39-41](file://docs/extensions/EXTENSION_GUIDE.md#L39-L41)

## 结论
LinlisWorkPanel 的扩展体系以“宿主管发现与反代、扩展管业务”为核心原则。开发者应在扩展仓库中实现完整 UI 与业务逻辑，通过 manifest 声明能力，通过同源代理安全访问，并通过 postMessage 与宿主进行必要交互。实时通信由宿主统一管理，扩展无需自行维护 WS 连接。遵循本指南可快速创建交互式面板、数据可视化组件与实时协作功能，同时保证安全性与可维护性。

[本节为总结性内容，不直接分析具体文件]

## 附录：扩展示例清单
以下为建议实现的扩展示例，便于开发者理解如何结合宿主能力构建实际功能：
- **交互式面板**：基于 ExtensionPanel 的通用 iframe，展示配置表单、按钮操作与结果反馈；通过宿主 API 读取群组信息与成员列表。
- **数据可视化组件**：在扩展 iframe 中使用图表库渲染消息统计、运行状态趋势；通过 liveBridge 的 LiveChatLine 投影获取最近消息。
- **实时协作功能**：在扩展 iframe 中监听宿主 WS 事件（通过宿主转发或扩展侧 WS），实现多人编辑、评论与状态同步；注意幂等性与重连恢复。

[本节为概念性示例，不直接分析具体文件]