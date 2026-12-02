# 核心 API 抽象

<cite>
**本文引用的文件**   
- [api.ts](file://src/api.ts)
- [api-tauri.ts](file://src/api-tauri.ts)
- [api-web.ts](file://src/api-web.ts)
- [vite.config.web.ts](file://vite.config.web.ts)
- [tauri-core.ts](file://src/stubs/tauri-core.ts)
- [App.tsx](file://src/App.tsx)
- [main.tsx](file://src/main.tsx)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构与构建期选择机制](#项目结构与构建期选择机制)
3. [统一 API 抽象层设计](#统一-api-抽象层设计)
4. [Tauri invoke 封装与类型契约](#tauri-invoke-封装与类型契约)
5. [桌面模式特殊处理逻辑](#桌面模式特殊处理逻辑)
6. [Web-only 功能降级策略](#web-only-功能降级策略)
7. [API 方法分类总览](#api-方法分类总览)
8. [调用示例与错误处理最佳实践](#调用示例与错误处理最佳实践)
9. [依赖关系与架构视图](#依赖关系与架构视图)
10. [性能与可维护性建议](#性能与可维护性建议)
11. [故障排查指南](#故障排查指南)
12. [结论](#结论)

## 引言
本文件聚焦前端核心 API 抽象层，目标是解释 `src/api.ts` 如何作为统一接口暴露给业务代码，同时说明 Tauri 桌面模式与 Web 模式的实现差异、认证绕过机制、Web-only 功能的降级方式，以及命令调用、响应处理和错误统一处理的完整设计。

该抽象层的核心价值是：上层 UI 和业务逻辑只依赖一个稳定的 `api` 对象，而不关心底层是 Tauri IPC、HTTP REST 还是 WebSocket；具体平台差异由构建期别名和三个实现文件共同承担。

## 项目结构与构建期选择机制
当前仓库通过 Vite 的 resolve.alias 在构建阶段决定使用哪个 API 实现：

- Tauri 桌面构建默认使用 `src/api.ts`，它直接调用 `@tauri-apps/api/core.invoke`。
- Web 构建通过 `vite.config.web.ts` 将相对路径 `./api` 或父级 `../api` 重定向到 `src/api-web.ts`，从而让浏览器环境走 fetch + WebSocket。
- `src/stubs/tauri-core.ts` 为浏览器环境提供 Tauri 模块桩，避免未替换路径时直接调用 invoke 导致运行时异常。

```mermaid
graph TB
App["应用组件<br/>App.tsx / main.tsx"] --> ApiImport["导入 ./api"]
ApiImport --> |Tauri 构建| ApiTs["src/api.ts<br/>Tauri invoke 实现"]
ApiImport --> |Web 构建| ApiWeb["src/api-web.ts<br/>fetch + WebSocket 实现"]
ApiTs --> TauriCore["@tauri-apps/api/core.invoke"]
ApiWeb --> Fetch["浏览器 fetch"]
ApiWeb --> WS["浏览器 WebSocket"]
WebBuild["vite.config.web.ts"] --> Alias["resolve.alias<br/>./api → api-web.ts"]
WebBuild --> Stub["stubs/tauri-core.ts"]
```

**图表来源**
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)
- [api.ts:1-2](file://src/api.ts#L1-L2)
- [api-web.ts:1-3](file://src/api-web.ts#L1-L3)
- [tauri-core.ts:1-4](file://src/stubs/tauri-core.ts#L1-L4)

**章节来源**
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)
- [api.ts:1-22](file://src/api.ts#L1-L22)
- [api-web.ts:1-45](file://src/api-web.ts#L1-L45)
- [tauri-core.ts:1-11](file://src/stubs/tauri-core.ts#L1-L11)

## 统一 API 抽象层设计
`src/api.ts` 暴露的对象包含三类内容：

1. **认证相关导出**：`requiresAuth`、`setAuthToken`、`getAuthToken`、`onUnauthorized`。
2. **统一的 `api` 对象**：所有业务调用入口，包括群组、消息、成员、营销、运行任务、设置、OCR、项目管理、共享经验、日志、扩展、版本发布、目标管理等。
3. **桌面模式语义**：桌面模式下不要求 JWT 登录，部分 Web-only 方法直接返回拒绝 Promise 或抛出错误。

这种设计的优点是：

- 上层代码只依赖 `api` 对象的稳定方法签名。
- 平台差异集中在 `api.ts`、`api-tauri.ts`、`api-web.ts` 三个文件中。
- 新增后端能力时，优先扩展 `api` 对象，再补充 Tauri 命令或 Web 路由。

```mermaid
classDiagram
class ApiDesktop {
+boolean requiresAuth
+setAuthToken(token)
+getAuthToken() string
+onUnauthorized(listener) function
+api
}
class ApiWeb {
+boolean requiresAuth
+setAuthToken(token)
+getAuthToken() string
+onUnauthorized(listener) function
+connectWS(onMessage) WebSocket
+api
}
class ApiTauri {
+api
}
ApiDesktop <|-- ApiTauri : "桌面实现"
ApiWeb ..> ApiDesktop : "共享契约"
```

**图表来源**
- [api.ts:14-244](file://src/api.ts#L14-L244)
- [api-web.ts:20-604](file://src/api-web.ts#L20-L604)
- [api-tauri.ts:13-181](file://src/api-tauri.ts#L13-L181)

**章节来源**
- [api.ts:14-244](file://src/api.ts#L14-L244)
- [api-web.ts:20-604](file://src/api-web.ts#L20-L604)
- [api-tauri.ts:13-181](file://src/api-tauri.ts#L13-L181)

## Tauri invoke 封装与类型契约
### 参数传递方式
Tauri 侧的命令调用统一通过 `invoke<T>(commandName, payload)` 完成。常见模式包括：

- 简单查询：`invoke<GroupState>("get_group_state", { groupId })`
- 创建资源：`invoke<GroupState>("create_group", { input })`
- 更新资源：`invoke<Member>("update_member_model_cmd", { memberId, model })`
- 无返回值操作：`invoke<void>("remove_member", { groupId, memberId })`
- 带可选参数的分页查询：`invoke<MessagePage>("list_messages_before", { groupId, beforeCreatedAt, beforeId, limit })`

### 返回值类型定义
每个 `invoke` 调用都带有泛型类型参数，例如：

- `GroupState`
- `Member`
- `MessagePage`
- `RoadmapItem`
- `Feature`
- `Experience`
- `LogEntry`
- `ProjectVersion`
- `Wave`

这些类型来自 `./types`，保证前端 TypeScript 能校验请求参数和响应结构。

### Promise 包装
`invoke` 本身返回 Promise，因此 `api` 中的方法可以直接返回 Promise，无需额外包装。对于不需要真实调用的 Web-only 方法，则显式返回 `Promise.reject(new Error(...))` 或同步抛出错误。

```mermaid
flowchart TD
Start["调用 api.createGroup(input)"] --> CheckMode{"是否 Tauri 构建?"}
CheckMode --> |是| Invoke["invoke('create_group', { input })"]
CheckMode --> |否| Fallback["Web-only 降级或错误"]
Invoke --> Success{"服务端成功?"}
Success --> |是| ReturnData["返回 GroupState"]
Success --> |否| ThrowError["抛出 Tauri 错误"]
Fallback --> End(["结束"])
ReturnData --> End
ThrowError --> End
```

**图表来源**
- [api.ts:37-41](file://src/api.ts#L37-L41)
- [api-tauri.ts:20-24](file://src/api-tauri.ts#L20-L24)
- [api-web.ts:154-164](file://src/api-web.ts#L154-L164)

**章节来源**
- [api.ts:29-114](file://src/api.ts#L29-L114)
- [api-tauri.ts:13-71](file://src/api-tauri.ts#L13-L71)

## 桌面模式特殊处理逻辑
桌面模式（Tauri）的关键行为如下：

| 行为 | 实现位置 | 说明 |
|---|---|---|
| 不要求登录 | `requiresAuth = false` | 桌面端信任本地进程，不走 Web JWT 流程 |
| 设置 Token 为空操作 | `setAuthToken(_token) => {}` | 忽略传入 token |
| 获取 Token 始终为空 | `getAuthToken() => null` | 桌面端不持有 Web 令牌 |
| 未授权监听器为空实现 | `onUnauthorized(_listener) => () => {}` | 桌面端不触发 401 回调 |
| login/register 拒绝 | `login` / `register` 返回拒绝 Promise | 明确提示桌面模式不使用 Web 登录注册 |
| verify 返回桌面身份 | `verify()` 返回固定子用户信息 | 用于初始化会话状态 |

```mermaid
sequenceDiagram
participant App as "应用启动"
participant Api as "api.ts"
participant UI as "UI 层"
App->>Api : 读取 requiresAuth
Api-->>App : false
App->>Api : setAuthToken(null)
Api-->>App : 空操作
App->>Api : getAuthToken()
Api-->>App : null
App->>Api : onUnauthorized(listener)
Api-->>App : 空注销函数
UI->>Api : login(...)
Api-->>UI : 拒绝并提示桌面模式不使用 Web 登录
```

**图表来源**
- [api.ts:14-28](file://src/api.ts#L14-L28)
- [api.ts:57-57](file://src/api.ts#L57-L57)

**章节来源**
- [api.ts:14-28](file://src/api.ts#L14-L28)
- [api.ts:57-57](file://src/api.ts#L57-L57)

## Web-only 功能降级策略
某些功能仅在 Web 服务可用，桌面模式需要保持类型一致但拒绝执行。常见降级方式包括：

1. **立即拒绝 Promise**：例如邀请链接预览、邀请接受、指标查询等。
2. **同步抛出错误**：例如 Agent 配置一键导入导出、Extension Host、PanelLive、A2A dispatch、路线图编排等。
3. **返回空数据**：例如 `listActiveRuns` 返回空数组，`listCliAdapters` 返回空列表。
4. **保留方法签名**：即使不可用，也保留相同参数和返回类型，避免上层调用方出现类型错误。

```mermaid
flowchart TD
Call["调用 Web-only 方法"] --> DesktopCheck{"是否桌面模式?"}
DesktopCheck --> |是| Reject["返回拒绝 Promise 或抛出错误"]
DesktopCheck --> |否| RealCall["调用真实 Web API"]
Reject --> Warn["上层捕获错误并提示"]
RealCall --> Result["返回正常结果"]
```

**图表来源**
- [api.ts:53-56](file://src/api.ts#L53-L56)
- [api.ts:106-109](file://src/api.ts#L106-L109)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [api.ts:212-231](file://src/api.ts#L212-L231)

**章节来源**
- [api.ts:53-56](file://src/api.ts#L53-L56)
- [api.ts:106-109](file://src/api.ts#L106-L109)
- [api.ts:166-175](file://src/api.ts#L166-L175)
- [api.ts:212-231](file://src/api.ts#L212-L231)

## API 方法分类总览
以下按职责对 `api` 对象进行分类说明。注意：同一类方法在 Tauri 和 Web 中可能对应不同底层实现，但对外签名保持一致。

### 群组管理
- `bootstrap`
- `getGroupState`
- `markGroupRead`
- `createGroup`
- `setGroupArchived`
- `updateGroupWorkspace`
- `getGroupAnnouncement`
- `setGroupAnnouncement`

### 成员与会话
- `addMember`
- `removeMember`
- `purgeMember`
- `setAdmin`
- `updateMemberModel`
- `setMemberApiKey`
- `setMemberApiUrl`
- `updateMemberWorkspace`
- `listJoinableUsers`
- `listPresence`

### 消息处理
- `sendMessage`
- `listMessagesBefore`
- `getMessageChannelPart`
- `voteMessage`
- `getMessageFeedback`

### Agent 配置与模型
- `getAgentModels`
- `listCliAdapters`
- `refreshAgentModels`
- `detectAgent`
- `agentConfigStatus`
- `agentConfigExport`
- `agentConfigImport`
- `agentConfigInstall`

### 项目管理与路线图
- `listRoadmapItems`
- `createRoadmapItem`
- `updateRoadmapItem`
- `deleteRoadmapItem`
- `listFeatures`
- `createFeature`
- `updateFeature`
- `deleteFeature`
- `listFeatureTasks`
- `createFeatureTask`
- `updateFeatureTask`
- `deleteFeatureTask`
- `getRoadmapState`
- `listRoadmapOrchestrations`
- `startRoadmapItem`
- `pauseRoadmapOrchestration`
- `resumeRoadmapOrchestration`
- `cancelRoadmapOrchestration`

### 运行任务与反馈
- `cancelRun`
- `retryRun`
- `setRunReview`
- `getRunPhases`
- `listActiveRuns`

### 共享经验与日志
- `saveExperience`
- `queryExperiences`
- `deleteExperience`
- `listLogs`
- `countLogs`
- `clearLogs`

### 系统设置与 OCR
- `getSettings`
- `updateSettings`
- `ocrImage`
- `ocrImageBase64`
- `getPresetRoles`

### 文件系统与扩展
- `listServerDir`
- `createServerDir`
- `listGroupExtensions`
- `setExtensionEnabled`
- `setPanelliveEnabled`
- `dispatchA2a`

### 版本发布与运维
- `checkForUpdate`
- `downloadUpdate`
- `exitAndInstall`
- `getVersionBoard`
- `createProjectVersion`
- `updateVersionRoadmap`
- `startVersionAsk`
- `cancelVersionAsk`
- `approveVersionWaves`
- `playWave`
- `pauseWave`
- `advanceWave`
- `playVersion`
- `pauseVersion`
- `releaseVersion`
- `opsReleaseStatus`
- `opsJob`
- `opsRunTestGate`
- `opsDeployCanary`

### 群组级目标管理
- `listGoals`
- `getGoal`
- `createGoal`
- `startGoal`
- `pauseGoal`
- `approveGoal`
- `abortGoal`
- `advanceGoal`
- `setGoalAutoAdvance`

**章节来源**
- [api.ts:29-243](file://src/api.ts#L29-L243)
- [api-tauri.ts:13-181](file://src/api-tauri.ts#L13-L181)
- [api-web.ts:105-595](file://src/api-web.ts#L105-L595)

## 调用示例与错误处理最佳实践
### 典型调用流程
以创建群组和发送消息为例：

1. 调用 `api.createGroup` 传入群组名称、工作区路径、所有者名称等。
2. Tauri 构建下调用 `create_group` 命令；Web 构建下发起 `/api/groups` POST。
3. 成功后返回 `GroupState`，UI 刷新群组列表。
4. 调用 `api.sendMessage` 传入群组 ID、发送者成员 ID、消息内容和提及成员。
5. Tauri 构建下调用 `send_message`；Web 构建下发起 `/api/messages` POST。

```mermaid
sequenceDiagram
participant UI as "界面"
participant Api as "api 抽象层"
participant Backend as "后端服务"
UI->>Api : createGroup({ name, workspacePath, ownerName })
Api->>Backend : Tauri invoke 或 HTTP POST
Backend-->>Api : GroupState
Api-->>UI : 返回群组状态
UI->>Api : sendMessage(groupId, senderMemberId, content, mentions)
Api->>Backend : Tauri invoke 或 HTTP POST
Backend-->>Api : 消息结果
Api-->>UI : 显示消息
```

**图表来源**
- [api.ts:37-41](file://src/api.ts#L37-L41)
- [api.ts:75-76](file://src/api.ts#L75-L76)
- [api-web.ts:154-164](file://src/api-web.ts#L154-L164)
- [api-web.ts:237-246](file://src/api-web.ts#L237-L246)

### 错误处理最佳实践
推荐在所有异步调用中使用 try/catch，并根据错误来源区分处理：

- **网络错误**：检查是否为连接失败、超时。
- **认证错误**：Web 模式下根据 `requiresAuth` 判断是否需要跳转登录。
- **权限错误**：提示用户没有权限执行该操作。
- **数据格式错误**：提示输入字段不正确。
- **服务器错误**：提示服务暂时不可用或稍后重试。
- **Web-only 功能**：捕获“仅 Web 服务可用”的错误，并在 UI 上隐藏或禁用相关按钮。

```mermaid
flowchart TD
TryCall["try { await api.someMethod(params) }"] --> Catch["catch (error)"]
Catch --> AuthCheck{"是否认证错误?"}
AuthCheck --> |是| Redirect["跳转到登录或清理 Token"]
AuthCheck --> |否| PermissionCheck{"是否权限不足?"}
PermissionCheck --> |是| ShowPermission["显示权限提示"]
PermissionCheck --> |否| ServerError{"是否服务器错误?"}
ServerError --> |是| Retry["提示重试或延迟重试"]
ServerError --> |否| Generic["显示通用错误"]
```

**图表来源**
- [api-web.ts:67-103](file://src/api-web.ts#L67-L103)
- [api.ts:25-28](file://src/api.ts#L25-L28)
- [api.ts:53-56](file://src/api.ts#L53-L56)

**章节来源**
- [api-web.ts:67-103](file://src/api-web.ts#L67-L103)
- [api.ts:25-28](file://src/api.ts#L25-L28)
- [api.ts:53-56](file://src/api.ts#L53-L56)

## 依赖关系与架构视图
### 文件依赖关系
- `src/App.tsx` 和 `src/main.tsx` 从 `./api` 导入认证相关导出。
- `src/api.ts` 依赖 `@tauri-apps/api/core.invoke`。
- `src/api-web.ts` 依赖浏览器 `fetch` 和 `WebSocket`。
- `vite.config.web.ts` 通过 alias 将 `./api` 指向 `api-web.ts`。
- `src/stubs/tauri-core.ts` 在浏览器环境中替代 `@tauri-apps/api/core`。

```mermaid
graph LR
App["App.tsx"] --> Api["api.ts"]
Main["main.tsx"] --> Api
Api --> Tauri["@tauri-apps/api/core"]
ApiWeb["api-web.ts"] --> Fetch["fetch"]
ApiWeb --> WS["WebSocket"]
Vite["vite.config.web.ts"] --> Alias["alias ./api → api-web.ts"]
Vite --> Stub["stubs/tauri-core.ts"]
```

**图表来源**
- [App.tsx:4-4](file://src/App.tsx#L4-L4)
- [main.tsx:4-4](file://src/main.tsx#L4-L4)
- [api.ts:1-2](file://src/api.ts#L1-L2)
- [api-web.ts:1-3](file://src/api-web.ts#L1-L3)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)
- [tauri-core.ts:1-4](file://src/stubs/tauri-core.ts#L1-L4)

**章节来源**
- [App.tsx:4-4](file://src/App.tsx#L4-L4)
- [main.tsx:4-4](file://src/main.tsx#L4-L4)
- [api.ts:1-2](file://src/api.ts#L1-L2)
- [api-web.ts:1-3](file://src/api-web.ts#L1-L3)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)
- [tauri-core.ts:1-4](file://src/stubs/tauri-core.ts#L1-L4)

## 性能与可维护性建议
1. **避免重复调用**：对 `getGroupState`、`getSettings` 等频繁读取的方法，建议在状态层缓存结果，减少重复 IPC 或 HTTP 请求。
2. **批量操作**：如果后端支持批量接口，应优先使用批量 API，而不是多次单条调用。
3. **错误边界**：在 UI 层增加错误边界，防止单个 API 失败导致整个页面崩溃。
4. **类型一致性**：新增 API 时，必须同时更新 `api.ts`、`api-tauri.ts`、`api-web.ts` 的类型和实现，避免类型漂移。
5. **Web-only 标记**：对仅 Web 可用的方法添加清晰注释，便于后续维护和测试覆盖。
6. **Token 生命周期**：Web 模式下应统一处理 Token 过期、刷新和清除逻辑，避免多处分散实现。

[本节为通用建议，不直接分析具体文件]

## 故障排查指南
### 常见问题
| 现象 | 可能原因 | 排查步骤 |
|---|---|---|
| 浏览器中调用 `invoke` 报错 | 使用了 Tauri 构建但未正确替换 alias | 检查 `vite.config.web.ts` 是否正确映射 `@tauri-apps/api/core` |
| Web 模式下无法登录 | Token 未写入 localStorage 或已过期 | 检查 `setAuthToken` 和 `getAuthToken` 行为 |
| 桌面模式调用 Web-only 方法报错 | 方法被设计为仅 Web 可用 | 捕获错误并隐藏相关 UI |
| 群组状态不一致 | 多次调用 `getGroupState` 未缓存 | 在状态层合并结果 |
| 消息发送失败 | 后端未返回预期结构 | 检查 `sendMessage` 返回类型和后端响应 |

**章节来源**
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)
- [api-web.ts:30-45](file://src/api-web.ts#L30-L45)
- [api.ts:53-56](file://src/api.ts#L53-L56)

## 结论
`src/api.ts` 作为核心 API 抽象层，承担了统一接口、平台适配、认证语义和错误边界的职责。Tauri 桌面模式通过 `invoke` 直接调用 Rust 命令，Web 模式通过 `api-web.ts` 将相同语义映射到 REST API 和 WebSocket。通过 Vite 的 alias 机制，上层代码无需感知底层实现差异。

在实际使用中，应遵循以下原则：

- 所有后端交互通过 `api` 对象进行。
- 对 Web-only 功能做好降级和提示。
- 对认证错误进行统一处理。
- 保持 Tauri 和 Web 实现的类型一致。
- 在 UI 层增加错误边界和重试机制。

这样既能保证多平台体验一致，又能降低长期维护成本。