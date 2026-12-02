# API 抽象层

<cite>
**本文引用的文件**   
- [src/api.ts](file://src/api.ts)
- [src/api-web.ts](file://src/api-web.ts)
- [src/api-tauri.ts](file://src/api-tauri.ts)
- [vite.config.web.ts](file://vite.config.web.ts)
- [src/stubs/tauri-core.ts](file://src/stubs/tauri-core.ts)
- [src/stubs/tauri-event.ts](file://src/stubs/tauri-event.ts)
- [src/App.tsx](file://src/App.tsx)
- [src/main.tsx](file://src/main.tsx)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与可靠性考虑](#性能与可靠性考虑)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)

## 引言
本文件面向“统一 API 抽象层”的设计与实现，目标是让上层业务代码（如 App、Shell、Chat、Workbench）无需关心运行环境是 Web 还是 Tauri 桌面。该抽象层通过以下机制达成目标：
- 统一接口：对外暴露一致的 `api` 对象，包含群组、消息、成员、营销、版本、日志、OCR、设置等能力。
- 环境适配：构建期通过 Vite alias 将 `./api` 指向不同实现；Web 模式使用 HTTP + WebSocket，Tauri 模式使用 `@tauri-apps/api/core.invoke`。
- 错误处理：Web 模式提供友好的状态码提示和未登录事件；Tauri 模式直接透传命令异常。
- 请求拦截器：Web 模式在 `apiFetch` 中集中注入认证头、处理 401、格式化错误信息。
- Host 抽象：通过 stub 模块屏蔽 Tauri 事件系统差异，使 Web 模式也能以相同事件语义消费后端推送。

## 项目结构
API 抽象层由三个关键前端文件和两个构建配置组成：
- `src/api.ts`：Tauri 模式的默认实现，所有方法最终调用 `invoke`。
- `src/api-web.ts`：Web 模式的实现，基于 `fetch` 与 `WebSocket`。
- `src/api-tauri.ts`：Tauri 模式的精简实现，用于 dispatcher 或测试场景。
- `vite.config.web.ts`：Web 构建时把 `./api` 别名为 `api-web.ts`，并把 Tauri 模块别名片到 stub。
- `src/stubs/*`：浏览器环境下对 Tauri 模块的桩实现，避免运行时缺失。

```mermaid
graph TB
App["应用代码<br/>App.tsx / main.tsx"] --> ApiAlias["导入 ./api"]
ApiAlias --> |Tauri 构建| ApiTs["src/api.ts"]
ApiAlias --> |Web 构建| ApiWeb["src/api-web.ts"]
ApiTs --> Invoke["@tauri-apps/api/core.invoke"]
ApiWeb --> Fetch["浏览器 fetch"]
ApiWeb --> WS["浏览器 WebSocket"]
ApiWeb --> StubCore["stubs/tauri-core.ts"]
ApiWeb --> StubEvent["stubs/tauri-event.ts"]
```

**图表来源**
- [src/App.tsx:4-4](file://src/App.tsx#L4-L4)
- [src/main.tsx:4-4](file://src/main.tsx#L4-L4)
- [src/api.ts:1-1](file://src/api.ts#L1-L1)
- [src/api-web.ts:1-3](file://src/api-web.ts#L1-L3)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)
- [src/stubs/tauri-core.ts:1-12](file://src/stubs/tauri-core.ts#L1-L12)
- [src/stubs/tauri-event.ts:1-231](file://src/stubs/tauri-event.ts#L1-L231)

**章节来源**
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src/api-web.ts:1-655](file://src/api-web.ts#L1-L655)
- [src/api-tauri.ts:1-182](file://src/api-tauri.ts#L1-L182)
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)

## 核心组件
### 统一 API 对象
`api` 对象是业务代码的唯一入口。它按功能域组织方法，包括：
- 认证与会话：`login`、`register`、`verify`、`setAuthToken`、`getAuthToken`、`onUnauthorized`。
- 群组与消息：`bootstrap`、`getGroupState`、`createGroup`、`sendMessage`、`listMessagesBefore`、`getMessageChannelPart`。
- 成员管理：`addMember`、`removeMember`、`purgeMember`、`setAdmin`、`updateMemberModel`。
- 营销与任务：`createMarketingCampaign`、`reviseMarketingCampaign`、`approveMarketingCampaign`、`exportMarketingCampaign`、`cancelRun`、`retryRun`、`setRunReview`。
- PM 工作流：Roadmap Items、Features、Feature Tasks、聚合状态。
- 共享记忆与日志：`saveExperience`、`queryExperiences`、`deleteExperience`、`listLogs`、`countLogs`、`clearLogs`。
- 运维与发布：`opsReleaseStatus`、`opsJob`、`opsRunTestGate`、`opsDeployCanary`。
- Agent 配置：`agentConfigStatus`、`agentConfigExport`、`agentConfigImport`、`agentConfigInstall`。
- 版本与 Wave：`createProjectVersion`、`playWave`、`pauseWave`、`advanceWave`、`playVersion`、`releaseVersion`。
- 设置与 OCR：`getSettings`、`updateSettings`、`ocrImage`、`ocrImageBase64`、`getPresetRoles`。

**章节来源**
- [src/api.ts:24-243](file://src/api.ts#L24-L243)
- [src/api-web.ts:105-604](file://src/api-web.ts#L105-L604)
- [src/api-tauri.ts:13-181](file://src/api-tauri.ts#L13-L181)

### 认证与权限模型
- Tauri 模式：`requiresAuth = false`，`verify` 返回固定桌面身份，不依赖 JWT。
- Web 模式：`requiresAuth = true`，从 `localStorage` 读取并维护 `authToken`，并在请求头注入 `Authorization: Bearer <token>`。
- 未授权回调：Web 模式暴露 `onUnauthorized`，当服务端返回 401 且非登录路径时触发全局登出流程。

**章节来源**
- [src/api.ts:14-22](file://src/api.ts#L14-L22)
- [src/api-web.ts:20-61](file://src/api-web.ts#L20-L61)

### 响应与错误处理
- Tauri 模式：`invoke` 失败直接抛出异常，错误信息来自 Rust 命令层。
- Web 模式：`apiFetch` 统一处理：
  - 非 2xx 响应时读取 body 文本。
  - 401 且非认证路径时触发 `emitUnauthorized`。
  - 使用 `STATUS_HINT` 映射生成友好中文错误提示。
  - 成功时解析 JSON 返回。

```mermaid
flowchart TD
Start(["发起请求"]) --> BuildHeaders["构建请求头<br/>Content-Type + Authorization"]
BuildHeaders --> Send["发送 HTTP 请求"]
Send --> Ok{"响应是否成功？"}
Ok --> |否| ReadBody["读取响应体文本"]
ReadBody --> Unauthorized{"状态码为 401 且非认证路径？"}
Unauthorized --> |是| EmitLogout["清空令牌并通知监听者"]
Unauthorized --> |否| FriendlyError["根据状态码生成友好错误"]
EmitLogout --> ThrowError["抛出错误"]
FriendlyError --> ThrowError
Ok --> |是| ParseJson["解析 JSON 并返回"]
```

**图表来源**
- [src/api-web.ts:85-103](file://src/api-web.ts#L85-L103)
- [src/api-web.ts:67-83](file://src/api-web.ts#L67-L83)

## 架构总览
下图展示从业务代码到后端通信的完整链路，以及 Web 与 Tauri 两种环境的分流方式。

```mermaid
sequenceDiagram
participant UI as "业务界面<br/>App.tsx"
participant API as "统一 API 抽象<br/>./api"
participant Impl as "具体实现<br/>api-web.ts / api.ts"
participant Transport as "传输层<br/>fetch / invoke"
participant Backend as "后端服务<br/>Axum / Tauri Commands"
UI->>API : 调用 api.login(...)
API->>Impl : 分发到当前环境实现
alt Web 模式
Impl->>Transport : fetch("/api/auth/login")
Transport-->>Impl : JSON 响应
Impl-->>UI : { token, user_id, username }
else Tauri 模式
Impl->>Transport : invoke("bootstrap"/"send_message"/...)
Transport-->>Impl : 命令结果
Impl-->>UI : 结构化数据
end
```

**图表来源**
- [src/App.tsx:4-4](file://src/App.tsx#L4-L4)
- [src/api-web.ts:105-124](file://src/api-web.ts#L105-L124)
- [src/api.ts:24-30](file://src/api.ts#L24-L30)

## 详细组件分析

### 环境检测与构建期别名
项目采用“构建期别名”而非“运行时动态 import”来切换实现：
- Tauri 构建：直接使用 `src/api.ts`。
- Web 构建：`vite.config.web.ts` 将 `./api` 别名重定向到 `src/api-web.ts`，并将 `@tauri-apps/api/core`、`plugin-dialog`、`api/event` 别名片到 `src/stubs/*`。

这意味着：
- 业务代码始终写 `import { api } from "./api"`。
- 打包产物中，Web 版不包含真实 Tauri 调用，而是走 fetch/WebSocket。
- Tauri 版则直接调用 Rust 命令。

```mermaid
flowchart TD
Import["业务代码 import './api'"] --> Alias["Vite resolve.alias"]
Alias --> |Web 构建| WebImpl["src/api-web.ts"]
Alias --> |Tauri 构建| TauriImpl["src/api.ts"]
WebImpl --> StubCore["stubs/tauri-core.ts"]
WebImpl --> StubEvent["stubs/tauri-event.ts"]
```

**图表来源**
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)
- [src/stubs/tauri-core.ts:1-12](file://src/stubs/tauri-core.ts#L1-L12)
- [src/stubs/tauri-event.ts:1-231](file://src/stubs/tauri-event.ts#L1-L231)

**章节来源**
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)
- [src/stubs/tauri-core.ts:1-12](file://src/stubs/tauri-core.ts#L1-L12)
- [src/stubs/tauri-event.ts:1-231](file://src/stubs/tauri-event.ts#L1-L231)

### Web 模式（api-web.ts）
Web 模式的核心职责：
- 维护认证令牌：`setAuthToken`、`getAuthToken`、`onUnauthorized`。
- 统一 HTTP 请求：`apiFetch` 负责头部注入、401 处理、错误格式化。
- 映射业务方法到 REST 端点：例如 `/api/groups`、`/api/messages`、`/api/settings`、`/api/logs`。
- 提供 WebSocket 连接：`connectWS` 用于实时事件。

关键设计点：
- `API_BASE` 为空字符串，表示相对路径，便于反向代理部署。
- `WS_BASE` 自动选择 `ws` 或 `wss`，保证 HTTPS 页面下不会触发混合内容问题。
- `STATUS_HINT` 提供用户可读的错误提示。
- 认证路径 `/api/auth/login`、`/api/auth/register` 不受 401 强制登出逻辑影响。

**章节来源**
- [src/api-web.ts:16-103](file://src/api-web.ts#L16-L103)
- [src/api-web.ts:105-604](file://src/api-web.ts#L105-L604)

### Tauri 模式（api.ts 与 api-tauri.ts）
Tauri 模式的核心职责：
- 所有方法通过 `invoke` 调用 Rust 命令。
- 不需要 JWT，`verify` 返回桌面身份。
- 部分仅 Web 的功能（如邀请链接、Agent 配置一键导入导出、扩展主机）在 Tauri 模式下抛出明确错误。

`api.ts` 与 `api-tauri.ts` 的差异：
- `api.ts` 更完整，包含更多业务方法（如 PM 编排、版本 Wave、A2A dispatch）。
- `api-tauri.ts` 是精简实现，适合 dispatcher 或测试场景。
- 两者都遵循相同的 `api` 对象结构，确保类型一致。

**章节来源**
- [src/api.ts:14-243](file://src/api.ts#L14-L243)
- [src/api-tauri.ts:13-181](file://src/api-tauri.ts#L13-L181)

### Host 抽象层（stubs）
Host 抽象层的目标是让 Web 模式也能以与 Tauri 相同的语义订阅事件：
- `stubs/tauri-core.ts`：`invoke`、`convertFileSrc`、`getCurrentWebviewWindow` 均抛出错误，防止误用。
- `stubs/tauri-event.ts`：基于 WebSocket 实现 `listen`、`emit`，模拟 Tauri 事件系统。
  - 维护共享 WebSocket 连接。
  - 心跳保活、断线重连、可见性变化恢复。
  - 将后端 payload 标准化为 camelCase，匹配 App 期望的事件形状。
  - 支持 `chat-event` 通用事件与按 kind 分发的具体事件。

```mermaid
classDiagram
class TauriCoreStub {
+invoke(cmd, args) Promise
+convertFileSrc(path) Promise
+getCurrentWebviewWindow() Promise
+appWindow undefined
}
class TauriEventStub {
-listeners Map
-sharedWs WebSocket
-authToken string
-heartbeatTimer timer
-linkState WsLinkState
+_setWebAuthToken(token) void
+listen(event, callback) Promise
+emit(event, payload) Promise
-ensureWs() void
-startHeartbeat(ws) void
-scheduleReconnect() void
}
TauriEventStub --> TauriCoreStub : "Web 构建时替代 @tauri-apps/api/core"
```

**图表来源**
- [src/stubs/tauri-core.ts:1-12](file://src/stubs/tauri-core.ts#L1-L12)
- [src/stubs/tauri-event.ts:1-231](file://src/stubs/tauri-event.ts#L1-L231)

**章节来源**
- [src/stubs/tauri-core.ts:1-12](file://src/stubs/tauri-core.ts#L1-L12)
- [src/stubs/tauri-event.ts:1-231](file://src/stubs/tauri-event.ts#L1-L231)

### API 调用流程图
以“发送消息”为例，展示 Web 与 Tauri 两种路径。

```mermaid
sequenceDiagram
participant UI as "聊天输入框"
participant API as "统一 API"
participant WebImpl as "api-web.ts"
participant TauriImpl as "api.ts"
participant Server as "后端服务"
UI->>API : sendMessage(groupId, senderId, content, mentions)
alt Web 模式
API->>WebImpl : 调用 api.sendMessage(...)
WebImpl->>Server : POST /api/messages
Server-->>WebImpl : { message, runIds }
WebImpl-->>UI : 返回消息与运行 ID
else Tauri 模式
API->>TauriImpl : 调用 invoke("send_message", ...)
TauriImpl->>Server : Rust 命令处理
Server-->>TauriImpl : 命令结果
TauriImpl-->>UI : 返回结构化数据
end
```

**图表来源**
- [src/api-web.ts:237-246](file://src/api-web.ts#L237-L246)
- [src/api.ts:75-76](file://src/api.ts#L75-L76)
- [src/api-tauri.ts:50-51](file://src/api-tauri.ts#L50-L51)

## 依赖关系分析
API 抽象层的依赖关系如下：
- 业务代码依赖 `./api`，不感知底层实现。
- `api-web.ts` 依赖浏览器原生 `fetch`、`WebSocket`，以及 `stubs/tauri-event.ts` 中的事件同步。
- `api.ts` 依赖 `@tauri-apps/api/core.invoke`。
- `vite.config.web.ts` 控制构建期别名，决定最终打包哪个实现。

```mermaid
graph LR
App["App.tsx"] --> Api["./api"]
Api --> |Tauri| ApiTs["api.ts"]
Api --> |Web| ApiWeb["api-web.ts"]
ApiWeb --> Fetch["fetch"]
ApiWeb --> WS["WebSocket"]
ApiWeb --> StubEvent["stubs/tauri-event.ts"]
ApiTs --> Invoke["@tauri-apps/api/core.invoke"]
```

**图表来源**
- [src/App.tsx:4-4](file://src/App.tsx#L4-L4)
- [src/api.ts:1-1](file://src/api.ts#L1-L1)
- [src/api-web.ts:1-3](file://src/api-web.ts#L1-L3)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)

**章节来源**
- [src/App.tsx:4-4](file://src/App.tsx#L4-L4)
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src/api-web.ts:1-655](file://src/api-web.ts#L1-L655)
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)

## 性能与可靠性考虑
- Web 模式：
  - `apiFetch` 集中处理错误，减少重复 try-catch。
  - 401 自动登出，避免无效请求持续消耗资源。
  - WebSocket 心跳与重连提升长连接稳定性。
- Tauri 模式：
  - 直接调用 Rust 命令，无网络开销，延迟更低。
  - 错误直接透传，便于调试后端命令。
- 通用建议：
  - 对高频查询（如日志列表、消息分页）应结合后端分页参数。
  - 对敏感操作（如删除成员、发布版本）应在 UI 层二次确认。
  - 对 WebSocket 事件应做去重与顺序校验，避免 UI 闪烁。

[本节为通用指导，不直接分析具体文件]

## 故障排查指南
### Web 模式常见问题
- 401 未登录：检查 `setAuthToken` 是否正确写入 `localStorage`，并确认 `onUnauthorized` 是否被触发。
- WebSocket 断开：查看 `stubs/tauri-event.ts` 中的重连逻辑，确认心跳是否正常发送。
- 跨域或混合内容：确认页面协议与 WebSocket 协议一致（HTTPS → wss）。

**章节来源**
- [src/api-web.ts:20-61](file://src/api-web.ts#L20-L61)
- [src/stubs/tauri-event.ts:63-89](file://src/stubs/tauri-event.ts#L63-L89)
- [src/stubs/tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)

### Tauri 模式常见问题
- `invoke` 报错：检查 Rust 命令签名是否与前端参数一致。
- 功能不可用：某些功能（如 Agent 配置导入、扩展主机）在 Tauri 模式下故意抛错，需切换到 Web 服务。

**章节来源**
- [src/api.ts:212-231](file://src/api.ts#L212-L231)
- [src/api-tauri.ts:159-168](file://src/api-tauri.ts#L159-L168)

## 结论
该 API 抽象层通过“构建期别名 + 统一对象 + 环境适配”实现了 Web 与 Tauri 的双模式运行。业务代码只需关注 `api` 对象的方法，无需关心底层是 HTTP 还是 IPC。Web 模式提供了完整的认证、错误处理与 WebSocket 支持；Tauri 模式则直接调用 Rust 命令，性能更高。Host 抽象层进一步屏蔽了事件系统的差异，使前后端交互保持一致的语义。未来若新增后端能力，只需在 `api-web.ts` 与 `api.ts` 中补充对应方法，即可保持上层代码稳定。