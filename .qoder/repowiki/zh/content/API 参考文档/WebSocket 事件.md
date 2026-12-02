# WebSocket 事件

<cite>
**本文引用的文件**   
- [realtimeWs.ts](file://src/observability/realtimeWs.ts)
- [releasingState.ts](file://src/observability/releasingState.ts)
- [tauri-event.ts](file://src/stubs/tauri-event.ts)
- [api-web.ts](file://src/api-web.ts)
- [eventRouting.ts](file://src/chat/eventRouting.ts)
- [chatEventBridge.ts](file://src/chat/chatEventBridge.ts)
- [stateReducers.ts](file://src/chat/stateReducers.ts)
- [presence.ts](file://src/accounts/presence.ts)
- [types.ts](file://src/types.ts)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与背压](#性能与背压)
8. [调试与故障排查](#调试与故障排查)
9. [结论](#结论)

## 引言
本文面向前端开发者，系统化说明 Linlis Work Panel 的 WebSocket 实时事件机制。内容覆盖连接建立、认证方式、连接管理、事件类型与消息格式、事件生命周期、重连策略、错误处理、订阅示例、状态同步模式、性能优化与背压控制，以及调试与排障指南。

该实现采用“共享 WebSocket + 事件桥 + 领域归并”的分层设计：底层负责连接、心跳、重连和链接状态；中间层把后端原始消息标准化为统一事件模型；上层按事件类型路由到在线状态、消息增量、运行任务等具体状态归并逻辑。

## 项目结构
WebSocket 相关代码主要分布在以下模块：
- 可观测性与连接状态：`src/observability/realtimeWs.ts`、`src/observability/releasingState.ts`
- Web 构建下的 Tauri 事件桩（实际 WebSocket 实现）：`src/stubs/tauri-event.ts`
- Web API 层（HTTP + 简易 WS 入口）：`src/api-web.ts`
- 聊天事件路由与桥接：`src/chat/eventRouting.ts`、`src/chat/chatEventBridge.ts`
- 聊天状态归并函数：`src/chat/stateReducers.ts`
- 在线状态归并与未读策略：`src/accounts/presence.ts`
- 全局类型定义（含 `ChatEvent`）：`src/types.ts`

```mermaid
graph TB
Client["浏览器前端"] --> ApiWeb["Web API 层<br/>api-web.ts"]
Client --> EventStub["Tauri 事件桩<br/>stubs/tauri-event.ts"]
EventStub --> Realtime["连接常量与策略<br/>observability/realtimeWs.ts"]
EventStub --> Releasing["发布期链接状态<br/>observability/releasingState.ts"]
EventStub --> Bridge["聊天事件桥<br/>chat/chatEventBridge.ts"]
Bridge --> Routing["事件路由<br/>chat/eventRouting.ts"]
Bridge --> StateRed["状态归并<br/>chat/stateReducers.ts"]
Bridge --> Presence["在线状态<br/>accounts/presence.ts"]
Bridge --> Types["全局类型<br/>types.ts"]
```

**图表来源**
- [api-web.ts:597-603](file://src/api-web.ts#L597-L603)
- [tauri-event.ts:63-80](file://src/stubs/tauri-event.ts#L63-L80)
- [realtimeWs.ts:1-41](file://src/observability/realtimeWs.ts#L1-L41)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [chatEventBridge.ts:1-89](file://src/chat/chatEventBridge.ts#L1-L89)
- [eventRouting.ts:1-36](file://src/chat/eventRouting.ts#L1-L36)
- [stateReducers.ts:1-120](file://src/chat/stateReducers.ts#L1-L120)
- [presence.ts:1-36](file://src/accounts/presence.ts#L1-L36)
- [types.ts:178-199](file://src/types.ts#L178-L199)

**章节来源**
- [api-web.ts:1-45](file://src/api-web.ts#L1-L45)
- [tauri-event.ts:1-30](file://src/stubs/tauri-event.ts#L1-L30)
- [realtimeWs.ts:1-41](file://src/observability/realtimeWs.ts#L1-L41)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [chatEventBridge.ts:1-26](file://src/chat/chatEventBridge.ts#L1-L26)
- [eventRouting.ts:1-15](file://src/chat/eventRouting.ts#L1-L15)
- [stateReducers.ts:1-13](file://src/chat/stateReducers.ts#L1-L13)
- [presence.ts:1-10](file://src/accounts/presence.ts#L1-L10)
- [types.ts:178-199](file://src/types.ts#L178-L199)

## 核心组件
- **连接与认证**
  - Web 构建下使用 `stubs/tauri-event.ts` 作为 `@tauri-apps/api/event` 的替代实现，维护一个共享 WebSocket。
  - 认证令牌通过 `api-web.ts` 的 `setAuthToken` 写入本地存储，并通知事件桩更新当前 token。
  - WebSocket URL 由 `wsUrl` 拼接协议、主机和 `/ws?token=` 查询参数构成。
- **心跳与保活**
  - 客户端每 `WS_CLIENT_HEARTBEAT_MS` 发送一次心跳，心跳 payload 由 `heartbeatPayload` 生成。
  - 心跳 kind 为 `heartbeat`，属于可忽略业务事件。
- **重连与发布期状态**
  - 断线后使用指数退避重连，最大延迟上限为 `WS_RECONNECT_MAX_MS`。
  - 断线期间进入“发布中/重连中”状态，周期性探测 `/api/health`，并在超时后提示用户手动刷新。
- **事件标准化与分发**
  - 收到后端消息后先 JSON 解析，再经 `normalizePayload` 转为驼峰字段，最后以 `chat-event` 事件名分发，同时支持按 `kind` 分发。
- **事件路由与状态归并**
  - `eventRouting.ts` 根据 `kind` 将事件分类为忽略、在线、编排、增量、运行、重同步或兜底刷新。
  - `chatEventBridge.ts` 调用路由结果，执行在线集合更新、未读计数、消息增量、运行状态更新、全量刷新或重同步。
  - `stateReducers.ts` 提供纯函数归并消息与运行状态，返回是否需要重新拉取快照。
  - `presence.ts` 提供在线状态合并与未读触发策略。

**章节来源**
- [api-web.ts:30-45](file://src/api-web.ts#L30-L45)
- [tauri-event.ts:63-89](file://src/stubs/tauri-event.ts#L63-L89)
- [tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)
- [realtimeWs.ts:34-41](file://src/observability/realtimeWs.ts#L34-L41)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [tauri-event.ts:91-119](file://src/stubs/tauri-event.ts#L91-L119)
- [eventRouting.ts:26-35](file://src/chat/eventRouting.ts#L26-L35)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)
- [stateReducers.ts:22-119](file://src/chat/stateReducers.ts#L22-L119)
- [presence.ts:12-35](file://src/accounts/presence.ts#L12-L35)

## 架构总览
下图展示从浏览器到后端事件的完整链路：HTTP 登录获取 token → 建立 WebSocket → 心跳保活 → 接收事件 → 标准化 → 路由 → 状态归并 → UI 刷新。

```mermaid
sequenceDiagram
participant Browser as "浏览器"
participant ApiWeb as "Web API 层"
participant EventStub as "事件桩"
participant Server as "后端服务"
participant Bridge as "聊天事件桥"
participant Reducers as "状态归并"
Browser->>ApiWeb : "登录 / 设置令牌"
ApiWeb-->>Browser : "保存令牌并同步事件桩"
Browser->>EventStub : "listen('chat-event')"
EventStub->>Server : "新建 WebSocket('/ws?token=...')"
Server-->>EventStub : "onopen"
EventStub->>EventStub : "启动心跳"
loop 心跳周期
EventStub->>Server : "发送 heartbeat"
end
Server-->>EventStub : "onmessage(JSON)"
EventStub->>EventStub : "normalizePayload"
EventStub->>Bridge : "dispatch('chat-event', payload)"
Bridge->>Bridge : "routeChatEvent"
alt 在线状态
Bridge->>Reducers : "applyPresence"
else 消息增量
Bridge->>Reducers : "applyMessageDelta"
else 运行状态
Bridge->>Reducers : "applyRunStatus"
else 重连提示
Bridge->>Bridge : "resync()"
else 其他
Bridge->>Bridge : "refresh()"
end
```

**图表来源**
- [api-web.ts:30-45](file://src/api-web.ts#L30-L45)
- [api-web.ts:597-603](file://src/api-web.ts#L597-L603)
- [tauri-event.ts:63-80](file://src/stubs/tauri-event.ts#L63-L80)
- [tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)
- [tauri-event.ts:185-197](file://src/stubs/tauri-event.ts#L185-L197)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)
- [eventRouting.ts:26-35](file://src/chat/eventRouting.ts#L26-L35)
- [stateReducers.ts:22-119](file://src/chat/stateReducers.ts#L22-L119)

## 详细组件分析

### 连接建立与认证流程
- 认证令牌来源
  - `api-web.ts` 暴露 `setAuthToken`，将 token 写入 `localStorage`，并通过动态导入通知事件桩更新当前 token。
  - 若 token 为空，则清除本地存储中的旧 token。
- WebSocket URL 构造
  - `stubs/tauri-event.ts` 的 `wsUrl` 根据页面协议选择 `wss:` 或 `ws:`，并附加 `/ws?token=`。
- 连接生命周期
  - `ensureWs` 负责创建或复用共享 WebSocket。
  - `onopen` 重置重连次数、停止发布期观察、发布连接状态、启动心跳，并派发重连完成事件。
  - `onclose` 停止心跳、启动发布期观察、调度重连。
  - `onerror` 尝试关闭连接，避免异常堆积。

```mermaid
flowchart TD
Start(["开始"]) --> CheckToken["读取或设置认证令牌"]
CheckToken --> BuildUrl["构造 WebSocket URL"]
BuildUrl --> EnsureConn{"已有连接且 URL 相同？"}
EnsureConn --> |是| UseExisting["复用现有连接"]
EnsureConn --> |否| CloseOld["关闭旧连接"]
CloseOld --> CreateNew["创建新 WebSocket"]
CreateNew --> OnOpen["onopen: 重置重连次数<br/>发布连接状态<br/>启动心跳"]
OnOpen --> Heartbeat["定时发送心跳"]
Heartbeat --> Message["onmessage: 解析并标准化"]
Message --> Dispatch["分发 chat-event 与 kind 事件"]
Dispatch --> End(["结束"])
```

**图表来源**
- [api-web.ts:30-45](file://src/api-web.ts#L30-L45)
- [tauri-event.ts:63-80](file://src/stubs/tauri-event.ts#L63-L80)
- [tauri-event.ts:166-184](file://src/stubs/tauri-event.ts#L166-L184)
- [tauri-event.ts:185-208](file://src/stubs/tauri-event.ts#L185-L208)

**章节来源**
- [api-web.ts:30-45](file://src/api-web.ts#L30-L45)
- [tauri-event.ts:63-89](file://src/stubs/tauri-event.ts#L63-L89)
- [tauri-event.ts:166-208](file://src/stubs/tauri-event.ts#L166-L208)

### 心跳与保活机制
- 心跳频率
  - 客户端每 `WS_CLIENT_HEARTBEAT_MS` 毫秒发送一次心跳。
- 心跳载荷
  - `heartbeatPayload` 生成包含 `kind` 和时间戳的 JSON 字符串。
- 心跳行为
  - 仅在连接处于打开状态时发送。
  - 发送失败时尝试关闭连接，触发重连流程。
- 可忽略事件
  - `isIgnorableWsKind` 将 `heartbeat` 和 `live_event` 视为可忽略的业务事件，不进入聊天主流程。

```mermaid
flowchart TD
Start(["心跳定时器"]) --> CheckOpen{"连接是否打开？"}
CheckOpen --> |否| Skip["跳过本次心跳"]
CheckOpen --> |是| Send["发送心跳载荷"]
Send --> ErrorCheck{"发送是否成功？"}
ErrorCheck --> |否| CloseTry["尝试关闭连接"]
ErrorCheck --> |是| Wait["等待下一个周期"]
CloseTry --> Reconnect["触发重连"]
Skip --> Wait
Wait --> End(["结束"])
```

**图表来源**
- [realtimeWs.ts:3-10](file://src/observability/realtimeWs.ts#L3-L10)
- [realtimeWs.ts:39-41](file://src/observability/realtimeWs.ts#L39-L41)
- [tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)

**章节来源**
- [realtimeWs.ts:3-10](file://src/observability/realtimeWs.ts#L3-L10)
- [realtimeWs.ts:39-41](file://src/observability/realtimeWs.ts#L39-L41)
- [tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)

### 重连机制与发布期状态
- 重连策略
  - 使用指数退避计算重连延迟，最小 1 秒，最大不超过 `WS_RECONNECT_MAX_MS`。
  - 每次重连尝试递增计数器，避免频繁重试。
- 发布期观察
  - 连接关闭后启动发布期观察，周期性探测 `/api/health`。
  - 在 `RELEASING_WINDOW_MS` 内显示“发布中/重连中”提示；超过窗口则标记为超时。
- 标签可见性恢复
  - 当页面从后台恢复为前台时，主动重建连接并派发重连完成事件，促使 UI 拉取最新数据。

```mermaid
stateDiagram-v2
[*] --> Connected
Connected --> Releasing : "连接关闭"
Releasing --> Timeout : "超过发布窗口"
Releasing --> Connected : "健康检查通过且连接恢复"
Timeout --> Connected : "手动刷新或外部恢复"
```

**图表来源**
- [realtimeWs.ts:34-37](file://src/observability/realtimeWs.ts#L34-L37)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [tauri-event.ts:37-61](file://src/stubs/tauri-event.ts#L37-L61)
- [tauri-event.ts:121-133](file://src/stubs/tauri-event.ts#L121-L133)
- [tauri-event.ts:154-164](file://src/stubs/tauri-event.ts#L154-L164)

**章节来源**
- [realtimeWs.ts:34-37](file://src/observability/realtimeWs.ts#L34-L37)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [tauri-event.ts:37-61](file://src/stubs/tauri-event.ts#L37-L61)
- [tauri-event.ts:121-133](file://src/stubs/tauri-event.ts#L121-L133)
- [tauri-event.ts:154-164](file://src/stubs/tauri-event.ts#L154-L164)

### 事件类型、消息格式与字段
- 统一事件类型
  - `ChatEvent` 定义在 `types.ts`，包含 `kind`、`groupId`、`runId`、`messageId`、`delta`、`status`、`error`、`channel`、`replace`、`phase`、`elapsedMs`、`totalMs`、`seq`、`deltaCount`、`rssMib`、`userId`、`online`、`onlineUserIds` 等字段。
- 标准化过程
  - `normalizePayload` 兼容后端可能使用的蛇形命名，将其映射为驼峰字段，确保前端消费端统一。
- 已知事件种类
  - `message_created`：新消息落地。
  - `message_delta`：流式增量，支持 `thinking`、`artifact`、`final` 等 channel，并可替换文本。
  - `run_status`：运行任务状态变化。
  - `run_heartbeat`：运行心跳，用于进度与阶段时间更新。
  - `scheduler_error`：调度错误。
  - `member_removed`：成员移除。
  - `presence` / `presence_snapshot`：在线状态变化或快照。
  - `ws_reconnected`：重连完成，触发全量刷新。
  - `heartbeat` / `live_event`：可忽略的控制面事件。

```mermaid
classDiagram
class ChatEvent {
+string kind
+string groupId
+string runId
+string messageId
+string delta
+string status
+string error
+string userId
+boolean online
+string[] onlineUserIds
+string channel
+boolean replace
+string phase
+number elapsedMs
+number totalMs
+number seq
+number deltaCount
+number rssMib
}
```

**图表来源**
- [types.ts:178-199](file://src/types.ts#L178-L199)
- [tauri-event.ts:91-113](file://src/stubs/tauri-event.ts#L91-L113)

**章节来源**
- [types.ts:178-199](file://src/types.ts#L178-L199)
- [tauri-event.ts:91-113](file://src/stubs/tauri-event.ts#L91-L113)

### 事件生命周期与路由
- 生命周期阶段
  - 接收消息 → 标准化 → 忽略判断 → 路由分类 → 状态归并 → 刷新或重同步。
- 路由规则
  - 忽略：心跳与控制面事件。
  - 在线：`presence` 与 `presence_snapshot`。
  - 编排：`orchestration_status`，触发当前群刷新。
  - 增量：`message_delta`，应用消息增量。
  - 运行：`run_status`，更新运行状态。
  - 重同步：`ws_reconnected`，触发全量重放。
  - 兜底：其他未知事件，触发刷新。

```mermaid
flowchart TD
Receive["接收事件"] --> Normalize["标准化字段"]
Normalize --> Ignore{"是否可忽略？"}
Ignore --> |是| Drop["丢弃事件"]
Ignore --> |否| Route["路由分类"]
Route --> Presence{"在线事件？"}
Presence --> |是| ApplyPresence["应用在线状态"]
Presence --> |否| Orchestration{"编排事件？"}
Orchestration --> |是| RefreshGroup["刷新群组"]
Orchestration --> |否| Delta{"消息增量？"}
Delta --> |是| ApplyDelta["应用消息增量"]
Delta --> |否| Run{"运行状态？"}
Run --> |是| ApplyRun["应用运行状态"]
Run --> |否| Resync{"重连事件？"}
Resync --> |是| FullResync["全量重同步"]
Resync --> |否| Fallback["兜底刷新"]
```

**图表来源**
- [eventRouting.ts:26-35](file://src/chat/eventRouting.ts#L26-L35)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)
- [stateReducers.ts:22-119](file://src/chat/stateReducers.ts#L22-L119)

**章节来源**
- [eventRouting.ts:26-35](file://src/chat/eventRouting.ts#L26-L35)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)

### 状态同步模式
- 在线状态同步
  - `presence.ts` 提供 `applyPresence`，支持快照替换与单用户上线/下线。
  - 未读策略：`shouldBumpUnread` 对 `message_created` 和完成的 `run_status` 触发未读计数。
- 消息增量同步
  - `stateReducers.ts` 的 `applyMessageDelta` 支持懒加载 thinking/artifact 通道，以及 final 通道的追加或替换。
  - 若消息不存在于当前快照，返回 `missing=true`，调用方触发刷新。
- 运行状态同步
  - `applyRunStatus` 更新运行状态、输出消息关联、错误信息与阶段时间。
  - 终态时收尾对应消息的 streaming 状态，并触发刷新。
  - `applyRunHeartbeat` 仅更新时间戳与阶段，不新增运行记录。

```mermaid
flowchart TD
Start(["状态同步入口"]) --> PresenceCheck{"是否为在线事件？"}
PresenceCheck --> |是| ApplyPresence["应用在线集合"]
PresenceCheck --> |否| UnreadCheck{"是否应增加未读？"}
UnreadCheck --> |是| BumpUnread["增加未读计数"]
UnreadCheck --> |否| DeltaCheck{"是否为消息增量？"}
DeltaCheck --> |是| ApplyDelta["应用消息增量"]
DeltaCheck --> |否| RunCheck{"是否为运行状态？"}
RunCheck --> |是| ApplyRun["应用运行状态"]
RunCheck --> |否| HeartbeatCheck{"是否为运行心跳？"}
HeartbeatCheck --> |是| ApplyHeartbeat["应用运行心跳"]
HeartbeatCheck --> |否| Refresh["触发刷新"]
ApplyPresence --> End(["结束"])
BumpUnread --> End
ApplyDelta --> End
ApplyRun --> End
ApplyHeartbeat --> End
Refresh --> End
```

**图表来源**
- [presence.ts:12-35](file://src/accounts/presence.ts#L12-L35)
- [stateReducers.ts:22-119](file://src/chat/stateReducers.ts#L22-L119)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)

**章节来源**
- [presence.ts:12-35](file://src/accounts/presence.ts#L12-L35)
- [stateReducers.ts:22-119](file://src/chat/stateReducers.ts#L22-L119)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)

### 事件订阅与消息处理示例
- 订阅聊天事件
  - 通过 `listen("chat-event", callback)` 订阅通用聊天事件。
  - 也可订阅特定 `kind` 事件，例如 `message_delta`、`run_status`。
- 消息处理建议
  - 在回调中调用 `dispatchChatEvent`，传入标准化后的 payload 与依赖注入对象。
  - 依赖包括获取当前群 ID、更新在线集合、增加未读、更新当前群状态、刷新与重同步、错误上报。
- 简单示例路径
  - 订阅入口：`stubs/tauri-event.ts` 的 `listen`。
  - 处理入口：`chatEventBridge.ts` 的 `dispatchChatEvent`。

**章节来源**
- [tauri-event.ts:211-223](file://src/stubs/tauri-event.ts#L211-L223)
- [chatEventBridge.ts:15-26](file://src/chat/chatEventBridge.ts#L15-L26)
- [chatEventBridge.ts:28-88](file://src/chat/chatEventBridge.ts#L28-L88)

## 依赖关系分析
- 低耦合分层
  - 连接层（`stubs/tauri-event.ts`）只负责连接、心跳、重连与事件分发。
  - 路由层（`eventRouting.ts`）只做分类，不产生副作用。
  - 桥接层（`chatEventBridge.ts`）组合路由与状态归并，并通过依赖注入解耦 UI 状态。
  - 状态层（`stateReducers.ts`、`presence.ts`）提供纯函数，便于测试与复用。
- 外部依赖
  - HTTP API：`/api/health` 用于发布期健康探测。
  - 全局类型：`types.ts` 定义 `ChatEvent`、`GroupState`、`TaskRun` 等。
- 潜在循环依赖
  - 当前实现通过依赖注入避免桥接层直接引用 React 状态，降低循环依赖风险。

```mermaid
graph LR
TauriEvent["stubs/tauri-event.ts"] --> RealtimeWs["observability/realtimeWs.ts"]
TauriEvent --> ReleasingState["observability/releasingState.ts"]
TauriEvent --> ChatEventBridge["chat/chatEventBridge.ts"]
ChatEventBridge --> EventRouting["chat/eventRouting.ts"]
ChatEventBridge --> StateReducers["chat/stateReducers.ts"]
ChatEventBridge --> Presence["accounts/presence.ts"]
ChatEventBridge --> Types["types.ts"]
```

**图表来源**
- [tauri-event.ts:1-30](file://src/stubs/tauri-event.ts#L1-L30)
- [realtimeWs.ts:1-41](file://src/observability/realtimeWs.ts#L1-L41)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [chatEventBridge.ts:1-26](file://src/chat/chatEventBridge.ts#L1-L26)
- [eventRouting.ts:1-15](file://src/chat/eventRouting.ts#L1-L15)
- [stateReducers.ts:1-13](file://src/chat/stateReducers.ts#L1-L13)
- [presence.ts:1-10](file://src/accounts/presence.ts#L1-L10)
- [types.ts:178-199](file://src/types.ts#L178-L199)

**章节来源**
- [tauri-event.ts:1-30](file://src/stubs/tauri-event.ts#L1-L30)
- [realtimeWs.ts:1-41](file://src/observability/realtimeWs.ts#L1-L41)
- [releasingState.ts:1-31](file://src/observability/releasingState.ts#L1-L31)
- [chatEventBridge.ts:1-26](file://src/chat/chatEventBridge.ts#L1-L26)
- [eventRouting.ts:1-15](file://src/chat/eventRouting.ts#L1-L15)
- [stateReducers.ts:1-13](file://src/chat/stateReducers.ts#L1-L13)
- [presence.ts:1-10](file://src/accounts/presence.ts#L1-L10)
- [types.ts:178-199](file://src/types.ts#L178-L199)

## 性能与背压
- 批量处理
  - 当前实现逐条处理事件，适合高频增量消息；对于大量离线积压，建议在服务端提供批量事件或序列号，前端按 `seq` 去重与排序。
- 背压控制
  - 建议在 `onmessage` 处加入轻量队列与节流，避免 UI 渲染阻塞；对 `message_delta` 可合并短时间内的多次增量。
- 渲染优化
  - `applyPresence` 返回原引用以避免多余渲染。
  - `stateReducers.ts` 返回 `missing` 标志，按需触发刷新而非无条件全量拉取。
- 资源占用
  - 心跳间隔可调；发布期健康探测间隔已固定，可根据部署环境调整。
- 网络优化
  - 复用共享 WebSocket，避免重复连接开销。
  - 重连使用指数退避，防止雪崩。

[本节为通用指导，不直接分析具体文件]

## 调试与故障排查
- 常见问题
  - 连接失败：检查 token 是否正确、HTTPS 页面是否使用 `wss`。
  - 心跳失败：检查服务器是否接受心跳并维持连接。
  - 事件丢失：检查 `seq` 是否有序，必要时触发重同步。
  - 发布期超时：检查 `/api/health` 是否可用，确认部署窗口是否结束。
- 调试建议
  - 在 `onmessage` 处打印标准化后的 payload，确认字段映射正确。
  - 在 `dispatchChatEvent` 中打印路由结果，确认事件分类符合预期。
  - 使用 `subscribeWsLinkState` 监听连接状态变化，辅助定位断连原因。
- 错误处理
  - HTTP 401 会触发登出流程，并通知事件桩清理 token。
  - WebSocket 错误会尝试关闭连接，触发重连。
  - 非 JSON 消息会被忽略，避免崩溃。

**章节来源**
- [api-web.ts:58-103](file://src/api-web.ts#L58-L103)
- [tauri-event.ts:185-208](file://src/stubs/tauri-event.ts#L185-L208)
- [realtimeWs.ts:14-28](file://src/observability/realtimeWs.ts#L14-L28)
- [releasingState.ts:13-31](file://src/observability/releasingState.ts#L13-L31)

## 结论
Linlis Work Panel 的 WebSocket 实时事件系统通过清晰的职责分离实现了高内聚、低耦合的连接管理与事件处理。连接层负责稳定性，路由层保证可扩展性，状态层提供可测试的纯函数。结合心跳、指数退避重连与发布期健康探测，系统在弱网与发布场景下具备良好韧性。未来可在批量事件、背压控制与增量合并方面进一步增强，以应对更高吞吐与更复杂的前端渲染需求。