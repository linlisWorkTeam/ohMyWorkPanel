# API 接口设计

<cite>
**本文引用的文件**   
- [src-tauri/src/web.rs](file://src-tauri/src/web.rs)
- [src-tauri/src/main_server.rs](file://src-tauri/src/main_server.rs)
- [src-tauri/src/a2a.rs](file://src-tauri/src/a2a.rs)
- [src/api-web.ts](file://src/api-web.ts)
- [src/api.ts](file://src/api.ts)
- [docs/api-web.md](file://docs/api-web.md)
- [docs/reference/api.md](file://docs/reference/api.md)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与限流](#性能与限流)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：接口规范与测试建议](#附录接口规范与测试建议)

## 引言
本文件面向 RESTful API 与 WebSocket 实时通信的接口设计，覆盖路由设计、请求响应格式、错误处理标准、WebSocket 连接与消息协议、A2A（Agent-to-Agent）控制面协议、版本管理、请求限流与缓存策略，以及 Swagger 文档生成与 API 测试最佳实践。后端基于 Axum 提供 HTTP 与 WebSocket，前端在 Web 构建中通过 `src/api-web.ts` 封装 fetch 与 WebSocket；桌面构建通过 Tauri invoke 调用 Rust 命令。

## 项目结构
- 后端服务入口与静态资源托管由 `main_server.rs` 负责，使用 Axum 启动并挂载前端静态目录。
- 所有 HTTP 路由与 WebSocket 处理器集中在 `web.rs`，包含鉴权中间件、群组/成员/消息/运行任务/设置/日志/扩展代理/A2A/运维等路由。
- A2A 控制面协议定义与校验逻辑位于 `a2a.rs`。
- 前端 Web API 封装位于 `api-web.ts`，桌面模式封装位于 `api.ts`。
- 薄参考索引位于 `docs/api-web.md`，通用参考说明位于 `docs/reference/api.md`。

```mermaid
graph TB
Client["浏览器或客户端"] --> WS["WebSocket /ws"]
Client --> HTTP["HTTP /api/*"]
HTTP --> Router["Axum 路由<br/>web.rs"]
WS --> Router
Router --> DB["SQLite 数据库"]
Router --> Scheduler["调度器/后台任务"]
Router --> Extensions["扩展/PanelLive 代理"]
Router --> A2A["A2A 控制面<br/>a2a.rs"]
Main["主进程<br/>main_server.rs"] --> Router
```

**图示来源**
- [src-tauri/src/main_server.rs:39-133](file://src-tauri/src/main_server.rs#L39-L133)
- [src-tauri/src/web.rs:3152-3199](file://src-tauri/src/web.rs#L3152-L3199)

**章节来源**
- [src-tauri/src/main_server.rs:39-133](file://src-tauri/src/main_server.rs#L39-L133)
- [src-tauri/src/web.rs:3152-3199](file://src-tauri/src/web.rs#L3152-L3199)
- [docs/api-web.md:1-131](file://docs/api-web.md#L1-L131)

## 核心组件
- 鉴权与访问控制
  - JWT 鉴权：支持 Header `Authorization: Bearer <token>` 与 WebSocket 查询参数 `?token=`。
  - 管理员与群权限：多数写操作需要管理员或群成员权限，部分接口要求“仅群主或平台管理员”。
- 路由层
  - 鉴权公开路由：注册、登录、健康检查、邀请预览。
  - 受保护路由：群组、成员、消息、运行任务、设置、OCR、预设角色、路线图/特性/任务、日志、经验、扩展代理、A2A、运维等。
- 实时通道
  - WebSocket `/ws`：心跳保活、在线用户快照、事件广播（消息创建、成员变更、运行状态、Live 事件等）。
- A2A 控制面
  - 技能白名单、载荷白名单、禁止音频/PCM 字段、会话生命周期控制、TTS 转发。
- 前端封装
  - Web 模式：fetch + WebSocket，统一错误提示、未授权回调、Token 持久化。
  - 桌面模式：Tauri invoke，不强制 JWT。

**章节来源**
- [src-tauri/src/web.rs:94-145](file://src-tauri/src/web.rs#L94-L145)
- [src/api-web.ts:16-103](file://src/api-web.ts#L16-L103)
- [src/api.ts:14-244](file://src/api.ts#L14-L244)

## 架构总览
后端以 Axum 为 HTTP 框架，提供 REST 与 WebSocket；前端在 Web 构建中使用 `api-web.ts` 直接调用后端，桌面构建使用 `api.ts` 通过 Tauri 调用 Rust 命令。

```mermaid
sequenceDiagram
participant FE as "前端"
participant API as "Axum 路由 web.rs"
participant DB as "SQLite"
participant S as "调度器/后台"
participant WS as "WebSocket 广播"
FE->>API : POST /api/auth/login
API->>DB : 验证用户名/密码
DB-->>API : 用户信息
API-->>FE : { token, user_id, username, isAdmin }
FE->>API : POST /api/messages
API->>DB : 写入消息/提及
API->>S : schedule_group(...)
API->>WS : 广播 message_created
FE->>WS : 订阅 /ws?token=...
WS-->>FE : 实时事件
```

**图示来源**
- [src-tauri/src/web.rs:195-291](file://src-tauri/src/web.rs#L195-L291)
- [src-tauri/src/web.rs:507-706](file://src-tauri/src/web.rs#L507-L706)
- [src-tauri/src/web.rs:710-810](file://src-tauri/src/web.rs#L710-L810)

## 详细组件分析

### 鉴权与访问控制
- 鉴权方式
  - HTTP：Header `Authorization: Bearer <JWT>`。
  - WebSocket：URL 查询参数 `?token=<JWT>`。
- 关键端点
  - 注册：`POST /api/auth/register`
  - 登录：`POST /api/auth/login`
  - 验证：`GET /api/auth/verify`
- 访问控制
  - 管理员：创建群组、添加成员、设置默认响应者、运维操作等。
  - 群权限：读取群消息、参与对话、查看活跃任务等。
  - 特殊限制：版本管理需“仅群主或平台管理员”；某些操作限制“只能以本人成员身份”。

```mermaid
flowchart TD
Start(["请求进入"]) --> CheckAuth{"是否携带有效 JWT?"}
CheckAuth --> |否| Unauthorized["返回 401 未授权"]
CheckAuth --> |是| CheckRole{"是否需要管理员/群权限?"}
CheckRole --> |否| Handle["执行业务逻辑"]
CheckRole --> |是| VerifyRole["校验角色/群成员"]
VerifyRole --> |失败| Forbidden["返回 403/400/404 等"]
VerifyRole --> |成功| Handle
Handle --> End(["返回结果"])
```

**图示来源**
- [src-tauri/src/web.rs:94-145](file://src-tauri/src/web.rs#L94-L145)
- [src-tauri/src/web.rs:301-312](file://src-tauri/src/web.rs#L301-L312)

**章节来源**
- [src-tauri/src/web.rs:94-145](file://src-tauri/src/web.rs#L94-L145)
- [src-tauri/src/web.rs:195-291](file://src-tauri/src/web.rs#L195-L291)
- [src-tauri/src/web.rs:301-312](file://src-tauri/src/web.rs#L301-L312)

### REST 路由与请求响应格式
- 分组与成员
  - GET/POST `/api/groups`
  - PUT `/api/groups/{id}/read`
  - GET `/api/presence`
  - GET/PUT `/api/groups/{id}/announcement`
  - PUT `/api/groups/{id}/workspace`
  - PUT `/api/groups/{id}/archive`
  - GET/POST `/api/groups/{group_id}/members`
  - DELETE `/api/groups/{group_id}/members/{member_id}`
  - DELETE `/api/groups/{group_id}/members/{member_id}/purge`
  - GET `/api/users/joinable?groupId=`
  - PUT `/api/members/{member_id}/model`
  - PUT `/api/members/{member_id}/workspace`
  - PUT `/api/groups/{group_id}/admin`
- 消息与任务
  - POST `/api/messages`
  - GET `/api/groups/{group_id}/messages`
  - GET `/api/groups/{group_id}/messages/{message_id}/parts/{channel}`
  - GET `/api/groups/{group_id}/runs`
  - GET `/api/groups/{group_id}/runs/active`
  - POST `/api/runs/{run_id}/cancel`
  - POST `/api/runs/{run_id}/retry`
  - POST `/api/runs/{run_id}/review`
- 设置/OCR/预设角色
  - GET/PUT `/api/settings`
  - POST `/api/ocr`、`/api/ocr/base64`
  - GET `/api/preset-roles`
  - GET `/api/adapters`
- 文件系统
  - GET `/api/fs/list?path=`
  - POST `/api/fs/mkdir`
- 日志/经验/运维
  - GET/DELETE `/api/logs`
  - GET `/api/logs/count`
  - POST/GET `/api/experiences`
  - DELETE `/api/experiences/{id}`
  - GET `/api/ops/release-status`、`/api/ops/job`
  - POST `/api/ops/test-gate`、`/api/ops/deploy-canary`
- 扩展代理与 A2A
  - GET/PUT `/api/groups/{id}/extensions`
  - PUT `/api/groups/{id}/extensions/panellive`
  - GET/POST `/api/extensions/panellive/{*path}`
  - POST `/api/extensions/panellive/events`
  - POST `/api/a2a/dispatch`
- 健康与指标
  - GET `/api/health`
  - GET `/api/metrics/latest`

请求体与响应体普遍采用 camelCase；错误响应多为字符串消息，配合 HTTP 状态码表达语义。

**章节来源**
- [docs/api-web.md:1-131](file://docs/api-web.md#L1-L131)
- [src-tauri/src/web.rs:3152-3199](file://src-tauri/src/web.rs#L3152-L3199)

### WebSocket 实时通信
- 连接建立
  - URL：`/ws?token=<JWT>`。
  - 首次连接：若携带有效 token，服务端记录在线用户并推送 presence_snapshot。
- 心跳机制
  - 服务端每 25 秒发送 heartbeat；客户端可回发含 “heartbeat” 文本触发 ACK。
- 事件广播
  - 使用 broadcast channel 向所有订阅者推送 ChatEvent 类型事件，包括：
    - message_created、member_added、member_removed、member_updated
    - run_status、presence、presence_snapshot、live_event、ws_reconnected
- 断线重连
  - 客户端掉队时收到 ws_reconnected 提示，便于前端做增量同步。

```mermaid
sequenceDiagram
participant C as "客户端"
participant W as "WebSocket 处理器"
participant P as "在线用户注册表"
participant B as "广播通道"
C->>W : 连接 /ws?token=...
W->>P : connect(userId)
P-->>W : 返回是否首次连接
W->>C : 推送 presence_snapshot
loop 心跳
W->>C : 推送 heartbeat
C->>W : 可选回传 heartbeat
end
B-->>W : 业务事件
W->>C : 转发事件
```

**图示来源**
- [src-tauri/src/web.rs:710-810](file://src-tauri/src/web.rs#L710-L810)

**章节来源**
- [src-tauri/src/web.rs:710-810](file://src-tauri/src/web.rs#L710-L810)

### A2A（Agent-to-Agent）控制面协议
- 信封结构
  - skill：已声明技能名（如 live.session.start、live.transcribe.result 等）。
  - group_id：目标群组。
  - session_id：可选会话标识。
  - payload：文本型载荷对象，禁止音频/PCM 字段，大小限制 8KB。
  - source/target：可选来源/目标标识。
- 校验规则
  - 技能白名单：仅限 Live 相关技能或扩展声明的技能。
  - 载荷白名单：仅允许 text、isFinal、final、lang、sessionId、chunks 等键。
  - 禁止媒体走私：payload 中不得出现 pcm/audio 等字段。
- 分发流程
  - 若 skill 以 live. 开头，走 PanelLive 上游控制面（本地 127.0.0.1），更新调度器的 Live 会话标记。
  - 其他扩展技能作为 host ack 接受，实际业务由扩展处理。

```mermaid
flowchart TD
In(["接收 A2aEnvelope"]) --> ValidateSkill{"技能是否在白名单?"}
ValidateSkill --> |否| RejectSkill["拒绝：未知或不支持的 skill"]
ValidateSkill --> |是| ValidatePayload["校验 payload 白名单与大小"]
ValidatePayload --> |失败| RejectPayload["拒绝：非法字段或过大"]
ValidatePayload --> |成功| Dispatch{"是否 live.* 技能?"}
Dispatch --> |是| PanelLive["调用 PanelLive 上游<br/>更新会话状态"]
Dispatch --> |否| HostAck["host ack：扩展自行处理"]
PanelLive --> Result["返回 A2aDispatchResult"]
HostAck --> Result
```

**图示来源**
- [src-tauri/src/a2a.rs:14-36](file://src-tauri/src/a2a.rs#L14-L36)
- [src-tauri/src/a2a.rs:38-107](file://src-tauri/src/a2a.rs#L38-L107)
- [src-tauri/src/a2a.rs:109-211](file://src-tauri/src/a2a.rs#L109-L211)
- [src-tauri/src/web.rs:2464-2526](file://src-tauri/src/web.rs#L2464-L2526)

**章节来源**
- [src-tauri/src/a2a.rs:14-211](file://src-tauri/src/a2a.rs#L14-L211)
- [src-tauri/src/web.rs:2464-2526](file://src-tauri/src/web.rs#L2464-L2526)

### 前端 API 封装与错误处理
- Web 模式
  - 统一 fetch 封装：自动附加 Authorization 头，非 2xx 抛出友好错误。
  - 未授权处理：401 且非登录路径时清空 Token 并触发 onUnauthorized 回调。
  - WebSocket：连接 `/ws?token=`，onmessage 透传原始文本事件。
- 桌面模式
  - 通过 Tauri invoke 调用 Rust 命令，无需 JWT。
  - 部分功能仅在 Web 服务可用，桌面模式抛错但保持类型一致。

```mermaid
sequenceDiagram
participant UI as "前端界面"
participant FE as "api-web.ts"
participant BE as "Axum 路由"
UI->>FE : 调用 api.login(...)
FE->>BE : POST /api/auth/login
BE-->>FE : { token, user_id, username, isAdmin }
FE->>FE : setAuthToken(token)
UI->>FE : 调用 api.sendMessage(...)
FE->>BE : POST /api/messages
BE-->>FE : { message, runIds }
FE->>FE : 连接 /ws?token=...
BE-->>FE : 实时事件
```

**图示来源**
- [src/api-web.ts:85-103](file://src/api-web.ts#L85-L103)
- [src/api-web.ts:105-124](file://src/api-web.ts#L105-L124)
- [src/api-web.ts:597-603](file://src/api-web.ts#L597-L603)

**章节来源**
- [src/api-web.ts:16-103](file://src/api-web.ts#L16-L103)
- [src/api.ts:14-244](file://src/api.ts#L14-L244)

## 依赖关系分析
- 路由与中间件
  - 鉴权中间件从 Header 与 Query 解析 token，校验 JWT。
  - request_id_middleware 为每个请求注入 X-Request-Id，便于追踪。
- 数据访问
  - 大量 SQL 查询与事务操作，涉及群组、成员、消息、任务、设置、日志、经验等。
- 后台任务
  - 调度器周期性轮询 queued 任务并派发。
  - 心跳保活、指标采集、模型目录同步等后台循环。
- 扩展与代理
  - 扩展列表与启用状态管理。
  - PanelLive 代理转发与事件桥接。

```mermaid
graph LR
AuthMW["鉴权中间件"] --> Routes["路由处理器"]
RIDMW["request_id 中间件"] --> Routes
Routes --> DB["数据库访问"]
Routes --> Sched["调度器"]
Routes --> Ext["扩展/PanelLive"]
Routes --> A2A["A2A 控制面"]
```

**图示来源**
- [src-tauri/src/web.rs:94-163](file://src-tauri/src/web.rs#L94-L163)
- [src-tauri/src/web.rs:2131-2177](file://src-tauri/src/web.rs#L2131-L2177)

**章节来源**
- [src-tauri/src/web.rs:94-163](file://src-tauri/src/web.rs#L94-L163)
- [src-tauri/src/web.rs:2131-2177](file://src-tauri/src/web.rs#L2131-L2177)

## 性能与限流
- 当前实现
  - 未发现全局请求限流中间件。
  - 存在若干配置项用于控制并发与超时（例如最大并发运行数、运行超时、上下文消息限制、委派深度、心跳间隔等）。
- 建议
  - 引入速率限制：按 IP/用户维度限制高频接口（如 OCR、A2A dispatch、runs/retry）。
  - 分页与上限：消息历史已有限制（limit 1-200），建议对日志、经验等接口也设置合理上限。
  - 缓存策略：
    - 静态资源：HTML 禁用缓存，JS/CSS 可使用强缓存+版本号。
    - 只读聚合数据：如 metrics/latest、preset-roles、adapters 可考虑短 TTL 缓存。
    - WebSocket：利用 presence_snapshot 与 ws_reconnected 减少全量拉取。

**章节来源**
- [src-tauri/src/web.rs:1648-1697](file://src-tauri/src/web.rs#L1648-L1697)
- [src-tauri/src/web.rs:1782-1788](file://src-tauri/src/web.rs#L1782-L1788)
- [src-tauri/src/web.rs:1356-1382](file://src-tauri/src/web.rs#L1356-L1382)

## 故障排查指南
- 常见错误
  - 401 未授权：缺少或无效 JWT；前端应清理 Token 并跳转登录。
  - 403 无权限：非管理员或无权操作；检查角色与群成员身份。
  - 404 不存在：群组/成员/任务等资源不存在。
  - 409 冲突：重复创建、状态不一致、扩展未启用等。
  - 422 数据格式不正确：字段缺失或类型不符。
  - 500/502/503：服务器内部错误、网关错误或插件内核不可用。
- 定位方法
  - 使用 X-Request-Id 关联一次请求与其产生的消息与 run 日志。
  - 关注 WebSocket 事件中的 run_id/message_id/status/error 字段。
  - 检查 A2A 载荷是否包含禁止字段或超出大小限制。

**章节来源**
- [src/api-web.ts:67-83](file://src/api-web.ts#L67-L83)
- [src-tauri/src/web.rs:147-163](file://src-tauri/src/web.rs#L147-L163)
- [src-tauri/src/a2a.rs:38-107](file://src-tauri/src/a2a.rs#L38-L107)

## 结论
本项目提供了完整的 RESTful API 与 WebSocket 实时通信能力，涵盖群组、成员、消息、任务、设置、日志、扩展代理与 A2A 控制面。鉴权采用 JWT，错误处理以 HTTP 状态码与人类可读消息为主。WebSocket 提供心跳保活与事件广播，适合实时协作场景。A2A 控制面通过技能与载荷白名单保障安全。建议在后续迭代中加入请求限流、更完善的缓存策略与 OpenAPI/Swagger 文档生成，以提升可观测性与开发者体验。

## 附录：接口规范与测试建议
- 接口设计规范
  - JSON 字段使用 camelCase。
  - 除注册、登录与健康检查外，均需 Bearer JWT。
  - 错误响应优先使用 HTTP 状态码，辅以简短中文或英文消息。
  - 分页接口明确 has_more 与 limit 范围。
- Swagger/OpenAPI 文档生成
  - 建议在后端使用 OpenAPI 注解或代码生成工具导出 schema，并与 docs/api-web.md 保持一致。
  - 将 WebSocket 事件协议单独维护为事件契约文档。
- API 测试最佳实践
  - 单元测试：针对鉴权、ACL、A2A 载荷校验、消息发送与调度派发。
  - 集成测试：端到端覆盖登录、创建群组、添加成员、发消息、WebSocket 事件消费。
  - 负载测试：模拟高并发消息与 runs/retry，验证限流与稳定性。
  - 回归测试：确保新增技能与扩展不影响既有 A2A 行为。

**章节来源**
- [docs/reference/api.md:1-19](file://docs/reference/api.md#L1-L19)
- [docs/api-web.md:1-131](file://docs/api-web.md#L1-L131)