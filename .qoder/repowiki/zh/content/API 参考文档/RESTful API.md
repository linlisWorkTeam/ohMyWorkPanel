# RESTful API

<cite>
**本文引用的文件**   
- [docs/reference/api.md](file://docs/reference/api.md)
- [docs/reference/ui-ux-redesign-brief.md](file://docs/reference/ui-ux-redesign-brief.md)
- [src-tauri/src/commands/mod.rs](file://src-tauri/src/commands/mod.rs)
- [src-tauri/src/accounts/auth.rs](file://src-tauri/src/accounts/auth.rs)
- [docs/epitaph/2026-07-19-v0.4-dual-mode.md](file://docs/epitaph/2026-07-19-v0.4-dual-mode.md)
</cite>

## 目录
1. [简介](#简介)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细接口说明](#详细接口说明)
6. [依赖关系分析](#依赖关系分析)
7. [性能与可用性](#性能与可用性)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录](#附录)

## 简介
本文件为 Linlis Work Panel 的 RESTful API 参考文档，覆盖 HTTP 端点、认证（JWT）、授权控制、WebSocket 实时事件、版本管理与兼容性策略，以及客户端集成最佳实践。项目采用 Tauri 桌面与 Axum Web 双模式运行：桌面端通过 IPC 调用 Rust 命令，Web 端通过 HTTP 暴露相同语义的 REST 接口；前端通过统一封装在运行时选择实现。

## 项目结构
- 后端服务
  - Tauri 桌面入口与命令层：`src-tauri/src/main.rs`、`src-tauri/src/commands/*.rs`
  - Web 服务器与路由：`src-tauri/src/main_server.rs`、`src-tauri/src/web.rs`
  - 认证与 JWT：`src-tauri/src/accounts/auth.rs`
  - 数据库与模型：`src-tauri/src/db.rs`、`src-tauri/src/models.rs`
- 前端 API 封装
  - Tauri 调用：`src/api.ts`
  - Web 调用：`src/api-web.ts`
  - 分发器：`src/api.ts`（根据构建别名选择实现）
- 文档
  - API 索引与原则：`docs/reference/api.md`
  - WebSocket 与示例：`docs/reference/ui-ux-redesign-brief.md`
  - 双模式历史决策：`docs/epitaph/2026-07-19-v0.4-dual-mode.md`

```mermaid
graph TB
FE["前端应用<br/>src/api.ts / src/api-web.ts"] --> IPC["Tauri IPC 命令<br/>src-tauri/src/commands/*.rs"]
FE --> HTTP["Axum Web 服务<br/>src-tauri/src/main_server.rs / web.rs"]
IPC --> DB["SQLite 数据层<br/>src-tauri/src/db.rs"]
HTTP --> DB
HTTP --> AUTH["认证与JWT<br/>src-tauri/src/accounts/auth.rs"]
```

图表来源
- [docs/epitaph/2026-07-19-v0.4-dual-mode.md:10-18](file://docs/epitaph/2026-07-19-v0.4-dual-mode.md#L10-L18)
- [src-tauri/src/commands/mod.rs:1-40](file://src-tauri/src/commands/mod.rs#L1-L40)
- [src-tauri/src/accounts/auth.rs:1-17](file://src-tauri/src/accounts/auth.rs#L1-L17)

章节来源
- [docs/epitaph/2026-07-19-v0.4-dual-mode.md:10-18](file://docs/epitaph/2026-07-19-v0.4-dual-mode.md#L10-L18)

## 核心组件
- 认证与授权
  - 使用 Argon2 哈希密码，JWT 签发与校验，默认有效期约 7 天。
  - 除注册、登录与健康检查外，API 需要 `Authorization: Bearer <JWT>`。
- 命令层（Tauri IPC）
  - 以 `#[tauri::command]` 暴露业务方法，如群组、成员、设置、工作流等。
- Web 路由层（Axum）
  - 提供 `/api/*` REST 路径，承载认证、群组、消息、任务、设置与 WebSocket。
- 数据模型
  - Group、Member、Message、Goal、TaskRun、RoadmapItem 等实体由 Rust 侧序列化到 JSON。

章节来源
- [docs/reference/api.md:5-10](file://docs/reference/api.md#L5-L10)
- [src-tauri/src/accounts/auth.rs:19-57](file://src-tauri/src/accounts/auth.rs#L19-L57)
- [src-tauri/src/commands/mod.rs:82-144](file://src-tauri/src/commands/mod.rs#L82-L144)

## 架构总览
下图展示从前端到后端的请求流程，包括认证、路由、命令处理与数据访问。

```mermaid
sequenceDiagram
participant Client as "客户端"
participant FE as "前端API封装<br/>src/api.ts / api-web.ts"
participant Auth as "认证中间件<br/>web.rs"
participant Router as "路由层<br/>web.rs"
participant Cmd as "命令处理器<br/>commands/*.rs"
participant DB as "数据库<br/>db.rs"
Client->>FE : "发起HTTP请求"
FE->>Auth : "携带Authorization头"
Auth-->>FE : "鉴权结果"
FE->>Router : "匹配REST路径"
Router->>Cmd : "调用具体命令"
Cmd->>DB : "读写数据"
DB-->>Cmd : "返回结果"
Cmd-->>Client : "JSON响应"
```

图表来源
- [docs/reference/api.md:5-10](file://docs/reference/api.md#L5-L10)
- [src-tauri/src/commands/mod.rs:82-144](file://src-tauri/src/commands/mod.rs#L82-L144)

## 详细接口说明

### 通用约定
- 内容类型：`application/json`
- 字段命名：JSON 字段通常使用 camelCase
- 认证：除公开接口外，需携带 `Authorization: Bearer <JWT>`
- 错误格式：服务端返回标准 HTTP 状态码与错误信息；具体字段以实际服务为准

章节来源
- [docs/reference/api.md:5-10](file://docs/reference/api.md#L5-L10)

### 认证接口

#### 登录
- URL：`POST /api/auth/login`
- 请求体：包含用户名与密码字段
- 成功响应：返回 JWT token
- 失败响应：未认证或参数错误时返回相应错误码

```mermaid
sequenceDiagram
participant Client as "客户端"
participant Auth as "认证接口"
participant JWT as "JWT签发"
Client->>Auth : "POST /api/auth/login"
Auth->>JWT : "验证凭据并签发JWT"
JWT-->>Auth : "token"
Auth-->>Client : "{ token }"
```

图表来源
- [docs/reference/ui-ux-redesign-brief.md:450-459](file://docs/reference/ui-ux-redesign-brief.md#L450-L459)
- [src-tauri/src/accounts/auth.rs:35-57](file://src-tauri/src/accounts/auth.rs#L35-L57)

章节来源
- [docs/reference/ui-ux-redesign-brief.md:450-459](file://docs/reference/ui-ux-redesign-brief.md#L450-L459)
- [src-tauri/src/accounts/auth.rs:35-57](file://src-tauri/src/accounts/auth.rs#L35-L57)

### 群组与消息

#### 创建群组
- URL：`POST /api/groups`
- 请求体：包含群组名称、所有者、工作区路径、预设角色等
- 成功响应：返回群组状态对象

章节来源
- [src-tauri/src/commands/mod.rs:146-196](file://src-tauri/src/commands/mod.rs#L146-L196)

#### 发送消息并触发 Agent
- URL：`POST /api/messages`
- 请求头：`Authorization: Bearer <JWT>`
- 请求体：包含群组ID、发送者成员ID、内容与提及成员ID列表
- 成功响应：返回消息对象或调度结果

章节来源
- [docs/reference/ui-ux-redesign-brief.md:461-467](file://docs/reference/ui-ux-redesign-brief.md#L461-L467)

### 目标与工作流

#### 创建目标（Goal）
- URL：`POST /api/groups/{groupId}/goals`
- 请求体：包含目标描述、预算参数、审批与自动推进开关
- 成功响应：返回 Goal 对象

章节来源
- [docs/reference/ui-ux-redesign-brief.md:469-474](file://docs/reference/ui-ux-redesign-brief.md#L469-L474)

#### 推进一步
- URL：`POST /api/goals/{goalId}/advance`
- 说明：可能阻塞数分钟，前端需具备超时与取消策略
- 成功响应：返回更新后的 Goal 对象

章节来源
- [docs/reference/ui-ux-redesign-brief.md:476-481](file://docs/reference/ui-ux-redesign-brief.md#L476-L481)

### 版本管理

#### 创建版本
- URL：`POST /api/project-versions`
- 请求体：包含群组ID、版本名、变更说明、模式等
- 成功响应：返回版本对象（含 kind、status 等字段）

章节来源
- [docs/reference/ui-ux-redesign-brief.md:483-489](file://docs/reference/ui-ux-redesign-brief.md#L483-L489)

### WebSocket 实时事件

- 连接地址：`/ws?token=<JWT>`
- 消息体关键字段：`kind`、`groupId`、`runId`、`messageId`、`delta`、`status`、`error`、`channel`、`phase`、`seq` 等
- 事件类型
  - `message_created`：新消息
  - `message_delta`：流式增量（channel=thinking/artifact/final，replace表示覆盖）
  - `run_status`：运行状态变化（queued/running/done/failed/canceled）
  - `run_heartbeat`：运行心跳（可选带耗时、RSS）
  - `scheduler_error`：调度错误
  - `member_removed`：成员被移除
  - `presence` / `presence_snapshot`：在线状态变化/快照
  - `ws_reconnected`：重连提示（前端应全量刷新）

```mermaid
flowchart TD
Start["建立WS连接<br/>/ws?token=JWT"] --> Receive["接收事件"]
Receive --> Kind{"事件类型"}
Kind --> |message_created| Msg["记录新消息"]
Kind --> |message_delta| Delta["增量渲染<br/>thinking/artifact/final"]
Kind --> |run_status| Run["更新运行状态"]
Kind --> |run_heartbeat| HB["心跳统计"]
Kind --> |scheduler_error| Err["记录调度错误"]
Kind --> |member_removed| Member["移除成员"]
Kind --> |presence*| Presence["在线状态"]
Kind --> |ws_reconnected| Reconnect["全量刷新"]
Msg --> End["继续监听"]
Delta --> End
Run --> End
HB --> End
Err --> End
Member --> End
Presence --> End
Reconnect --> End
```

图表来源
- [docs/reference/ui-ux-redesign-brief.md:398-412](file://docs/reference/ui-ux-redesign-brief.md#L398-L412)

章节来源
- [docs/reference/ui-ux-redesign-brief.md:398-412](file://docs/reference/ui-ux-redesign-brief.md#L398-L412)

## 依赖关系分析
- 认证依赖
  - 密码哈希：Argon2
  - JWT：jsonwebtoken（签发、解码、校验）
- 命令层依赖
  - 数据库：rusqlite
  - 调度器：SchedulerState（含事件发送、取消、会话等）
- 前端依赖
  - Tauri invoke（桌面）
  - fetch + WebSocket（Web）

```mermaid
classDiagram
class Claims {
+string sub
+string username
+number exp
}
class AuthService {
+hashPassword(password) string
+verifyPassword(password, hash) bool
+create_jwt(user_id, username) string
+validate_jwt(token) Claims
}
class Commands {
+bootstrap() Bootstrap
+get_group_state(groupId) GroupState
+update_runtime_settings(settings) RuntimeSettings
+create_group(input) GroupState
}
AuthService --> Claims : "签发/校验"
Commands --> AuthService : "鉴权(间接)"
```

图表来源
- [src-tauri/src/accounts/auth.rs:12-57](file://src-tauri/src/accounts/auth.rs#L12-L57)
- [src-tauri/src/commands/mod.rs:82-144](file://src-tauri/src/commands/mod.rs#L82-L144)

章节来源
- [src-tauri/src/accounts/auth.rs:12-57](file://src-tauri/src/accounts/auth.rs#L12-L57)
- [src-tauri/src/commands/mod.rs:82-144](file://src-tauri/src/commands/mod.rs#L82-L144)

## 性能与可用性
- 长操作保护
  - 推进一步等长耗时接口需前端实现超时与取消策略，避免阻塞UI。
- 并发控制
  - 自动推进存在并发冲突（409），客户端需重试与幂等处理。
- 权限预检
  - 写操作前进行权限校验，403 后只读内容保留。
- 双运行时一致性
  - 同名 API 在 Tauri 与 Web 上保持一致语义；Web 构建不得依赖 Tauri invoke。

章节来源
- [docs/reference/ui-ux-redesign-brief.md:476-481](file://docs/reference/ui-ux-redesign-brief.md#L476-L481)
- [openspec/changes/0002-frontend-workbench-redesign/acceptance.md:30-38](file://openspec/changes/0002-frontend-workbench-redesign/acceptance.md#L30-L38)

## 故障排查指南
- 认证失败
  - 检查 JWT 是否过期或签名不匹配；确认 Authorization 头正确传递。
- 权限不足
  - 确认当前用户为活跃成员且具备群主或管理员权限。
- 长操作超时
  - 前端需捕获超时并提示用户；必要时取消后台任务。
- WebSocket 断线
  - 收到 `ws_reconnected` 后执行全量刷新，确保状态一致。

章节来源
- [src-tauri/src/accounts/auth.rs:35-57](file://src-tauri/src/accounts/auth.rs#L35-L57)
- [docs/reference/ui-ux-redesign-brief.md:398-412](file://docs/reference/ui-ux-redesign-brief.md#L398-L412)

## 结论
本项目提供统一的 RESTful API 与 WebSocket 实时通道，支持 Tauri 桌面与 Web 双模式运行。认证基于 JWT，授权按群组角色控制。建议客户端遵循统一封装、幂等与超时策略，并在版本升级时关注向后兼容与废弃策略。

## 附录

### 认证机制（JWT）
- 算法与密钥：使用固定密钥签发与校验 JWT。
- 有效期：默认约 7 天。
- 字段：sub（user_id）、username、exp（过期时间）。

章节来源
- [src-tauri/src/accounts/auth.rs:8-17](file://src-tauri/src/accounts/auth.rs#L8-L17)
- [src-tauri/src/accounts/auth.rs:35-57](file://src-tauri/src/accounts/auth.rs#L35-L57)

### 授权控制
- 群组级权限：仅群主或管理员可执行敏感操作（如版本管理）。
- 平台锁定：系统自举 Agent 不可修改或移除。

章节来源
- [src-tauri/src/commands/mod.rs:331-353](file://src-tauri/src/commands/mod.rs#L331-L353)
- [src-tauri/src/commands/mod.rs:65-80](file://src-tauri/src/commands/mod.rs#L65-L80)

### 速率限制策略
- 当前仓库未显式实现全局速率限制；建议在网关或反向代理层配置限流策略，并结合业务场景对关键接口（如 advance）做并发控制。

[本节为通用指导，无需代码引用]

### API 版本管理与兼容性
- 版本策略：保持 IPC 签名与 Web 语义一致；新增字段优先向后兼容。
- 废弃策略：废弃字段需保留过渡期并提供迁移指引。
- 发布清单：桌面端通过 update.json 获取最新版本与下载链接。

章节来源
- [docs/epitaph/2026-07-19-v0.4-dual-mode.md:77-82](file://docs/epitaph/2026-07-19-v0.4-dual-mode.md#L77-L82)
- [src-tauri/src/commands/mod.rs:318-325](file://src-tauri/src/commands/mod.rs#L318-L325)

### 客户端集成指南与最佳实践
- 统一封装
  - 前端通过 `api.ts`（Tauri）与 `api-web.ts`（Web）暴露同名方法，避免直接区分平台。
- 认证流程
  - 登录后保存 JWT，并在后续请求中携带 Authorization 头。
- 错误处理
  - 对 401/403/409/5xx 分别处理：重新登录、权限提示、重试与降级。
- 实时通信
  - 连接 `/ws?token=`，处理各类事件；收到重连提示后全量刷新。
- 性能优化
  - 长操作使用超时与取消；批量请求合并；避免重复订阅。

章节来源
- [docs/reference/ui-ux-redesign-brief.md:413-449](file://docs/reference/ui-ux-redesign-brief.md#L413-L449)
- [docs/reference/api.md:5-10](file://docs/reference/api.md#L5-L10)