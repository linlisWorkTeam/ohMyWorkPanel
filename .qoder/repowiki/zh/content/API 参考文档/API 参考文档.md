# API 参考文档

<cite>
**本文引用的文件**   
- [src/api-web.ts](file://src/api-web.ts)
- [src/api-tauri.ts](file://src/api-tauri.ts)
- [src/api.ts](file://src/api.ts)
- [src/stubs/tauri-event.ts](file://src/stubs/tauri-event.ts)
- [src/chat/eventRouting.ts](file://src/chat/eventRouting.ts)
- [src/chat/chatEventBridge.ts](file://src/chat/chatEventBridge.ts)
- [src-tauri/src/web.rs](file://src-tauri/src/web.rs)
- [src-tauri/src/main_server.rs](file://src-tauri/src/main_server.rs)
- [src-tauri/src/commands/mod.rs](file://src-tauri/src/commands/mod.rs)
- [docs/api-web.md](file://docs/api-web.md)
- [docs/reference/ui-ux-redesign-brief.md](file://docs/reference/ui-ux-redesign-brief.md)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构与接口分层](#项目结构与接口分层)
3. [认证与权限控制](#认证与权限控制)
4. [RESTful HTTP 接口总览](#restful-http-接口总览)
5. [WebSocket 实时事件](#websocket-实时事件)
6. [Tauri IPC 命令接口](#tauri-ipc-命令接口)
7. [错误处理、状态码与请求追踪](#错误处理状态码与请求追踪)
8. [客户端集成示例](#客户端集成示例)
9. [性能与速率限制建议](#性能与速率限制建议)
10. [故障排查指南](#故障排查指南)
11. [结论](#结论)

## 引言
本 API 参考文档面向 Linlis Work Panel（ohMyWorkPanel）的 Web 端、桌面端和外部系统集成者，覆盖三类接口：
- RESTful HTTP 接口：群组、成员、消息、运行任务、设置、文件系统、营销、路线图、版本与 Wave、日志、经验、运维等。
- WebSocket 实时事件：在线状态、消息增量、运行状态、重连提示等。
- Tauri IPC 命令：桌面端通过 `invoke` 调用的本地命令。

当前仓库采用“双模式”架构：Web 构建使用 `src/api-web.ts` 调用 `/api/*` 与 `/ws`；桌面构建使用 `src/api.ts` / `src/api-tauri.ts` 调用 Rust 侧 Tauri 命令。后端路由与鉴权逻辑集中在 `src-tauri/src/web.rs`，Web 服务器入口在 `src-tauri/src/main_server.rs`。

**章节来源**
- [docs/api-web.md:1-13](file://docs/api-web.md#L1-L13)
- [docs/reference/ui-ux-redesign-brief.md:398-415](file://docs/reference/ui-ux-redesign-brief.md#L398-L415)

## 项目结构与接口分层
系统分为前端 API 适配层、后端 HTTP 路由层、后端 Tauri 命令层和实时事件通道：
- 前端 API 适配层：
  - Web 模式：`src/api-web.ts` 封装 `fetch` + WebSocket。
  - 桌面模式：`src/api.ts` 与 `src/api-tauri.ts` 封装 `@tauri-apps/api/core.invoke`。
- 后端 Web 服务：
  - Axum 路由、JWT 鉴权、WebSocket 广播、数据库访问集中在 `src-tauri/src/web.rs`。
  - Web 进程启动、静态资源、调度器、指标、Codex 代理由 `src-tauri/src/main_server.rs` 管理。
- 后端 Tauri 命令：
  - 业务命令注册在 `src-tauri/src/commands/mod.rs` 及子模块中。
- 实时事件桥接：
  - 前端 WebSocket stub 将服务端事件归一化为 `chat-event`，再由 `eventRouting.ts` 分类、`chatEventBridge.ts` 应用状态变更。

```mermaid
graph TB
Client["浏览器或桌面 UI"] --> ApiLayer["前端 API 适配层<br/>api-web.ts / api.ts / api-tauri.ts"]
ApiLayer --> Http["HTTP 接口<br/>/api/*"]
ApiLayer --> Ws["WebSocket<br/>/ws?token="]
Http --> WebRouter["Axum 路由与鉴权<br/>web.rs"]
Ws --> WebRouter
WebRouter --> Db["SQLite 数据层"]
WebRouter --> Scheduler["调度器与 Agent 运行"]
WebRouter --> Presence["在线状态注册表"]
WebRouter --> Events["WebSocket 广播通道"]
Events --> Client
```

**图表来源**
- [src/api-web.ts:16-103](file://src/api-web.ts#L16-L103)
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src-tauri/src/web.rs:1-145](file://src-tauri/src/web.rs#L1-L145)
- [src-tauri/src/main_server.rs:67-132](file://src-tauri/src/main_server.rs#L67-L132)

**章节来源**
- [src/api-web.ts:1-15](file://src/api-web.ts#L1-L15)
- [src/api.ts:1-23](file://src/api.ts#L1-L23)
- [src-tauri/src/web.rs:86-145](file://src-tauri/src/web.rs#L86-L145)
- [src-tauri/src/main_server.rs:39-132](file://src-tauri/src/main_server.rs#L39-L132)

## 认证与权限控制
### 认证机制
- Web 登录与注册：
  - `POST /api/auth/register`：公开接口，返回 JWT。
  - `POST /api/auth/login`：公开接口，返回 JWT。
  - `GET /api/auth/verify`：需要 JWT，返回用户标识与管理员标志。
- Token 传递方式：
  - HTTP：请求头 `Authorization: Bearer <JWT>`。
  - WebSocket：URL 查询参数 `?token=<JWT>`。
- 桌面模式：
  - `src/api.ts` 声明 `requiresAuth = false`，`verify()` 直接返回桌面身份，不依赖 JWT。

### 权限模型
- 全局管理员：
  - 创建群组、刷新模型目录、部分运维接口受管理员控制。
- 群级权限：
  - 多数群组接口要求具备群访问权限；发送消息需为活跃成员且可代表该成员发言。
- 成员角色：
  - 支持用户、Agent、Chatbot 成员；群管理员与群主拥有更高权限。
- 邀请链接：
  - 无鉴权预览，接受邀请后绑定当前登录用户。

```mermaid
sequenceDiagram
participant Client as "客户端"
participant Auth as "/api/auth/login"
participant Store as "本地存储"
participant WS as "/ws?token="
participant Router as "web.rs 鉴权中间件"
Client->>Auth : POST /api/auth/login
Auth-->>Client : { token, user_id, username, isAdmin }
Client->>Store : 保存 ohmyworkpanel_auth_token
Client->>WS : 连接 /ws?token=...
WS->>Router : 解析 query.token 并验证 JWT
Router-->>WS : 鉴权通过
WS-->>Client : presence_snapshot、心跳、事件
```

**图表来源**
- [src/api-web.ts:20-65](file://src/api-web.ts#L20-L65)
- [src-tauri/src/web.rs:119-145](file://src-tauri/src/web.rs#L119-L145)
- [src-tauri/src/web.rs:710-720](file://src-tauri/src/web.rs#L710-L720)

**章节来源**
- [docs/api-web.md:5-12](file://docs/api-web.md#L5-L12)
- [src/api-web.ts:20-65](file://src/api-web.ts#L20-L65)
- [src/api.ts:14-22](file://src/api.ts#L14-L22)
- [src-tauri/src/web.rs:119-145](file://src-tauri/src/web.rs#L119-L145)

## RESTful HTTP 接口总览
以下接口以 `src/api-web.ts` 与 `docs/api-web.md` 为准；字段命名通常为 camelCase。

### 鉴权
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| POST | `/api/auth/register` | 公开 | 注册账号，返回 JWT |
| POST | `/api/auth/login` | 公开 | 登录，返回 JWT |
| GET | `/api/auth/verify` | JWT | 校验当前用户身份 |

### 群组与成员
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/groups` | JWT | 列出当前用户可见群组 |
| POST | `/api/groups` | JWT | 创建群组 |
| GET | `/api/groups/{id}` | JWT | 获取群组状态 |
| PUT | `/api/groups/{id}/read` | JWT | 标记已读 |
| PUT | `/api/groups/{id}/archive` | JWT | 归档群组 |
| GET/PUT | `/api/groups/{id}/announcement` | JWT | 读取/设置群公告 |
| PUT | `/api/groups/{id}/workspace` | JWT | 更新工作区路径 |
| GET | `/api/presence` | JWT | 在线用户 ID 列表 |
| GET/POST | `/api/groups/{group_id}/members` | JWT | 成员列表与添加成员 |
| DELETE | `/api/groups/{group_id}/members/{member_id}` | JWT | 软移除成员 |
| DELETE | `/api/groups/{group_id}/members/{member_id}/purge` | JWT | 永久删除成员 |
| GET | `/api/users/joinable?groupId=` | JWT（管理员） | 可加入的用户 |
| GET | `/api/invites/{token}` | 公开 | 邀请预览 |
| POST | `/api/invites/{token}/accept` | JWT | 接受邀请 |
| PUT | `/api/members/{member_id}/model` | JWT | 更新成员模型 |
| PUT | `/api/members/{member_id}/workspace` | JWT | 更新成员工作区 |
| PUT | `/api/groups/{group_id}/admin` | JWT | 设置群管理员 |

### 消息与运行任务
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| POST | `/api/messages` | JWT | 发送消息，可能触发 Agent 运行 |
| GET | `/api/groups/{group_id}/messages` | JWT | 历史消息分页 |
| GET | `/api/groups/{group_id}/messages/{message_id}/parts/{channel}` | JWT | 获取 thinking/artifact 分段 |
| GET | `/api/groups/{group_id}/runs` | JWT | 运行列表 |
| GET | `/api/groups/{group_id}/runs/active` | JWT | 活动运行 |
| POST | `/api/runs/{run_id}/cancel` | JWT | 取消运行 |
| POST | `/api/runs/{run_id}/retry` | JWT | 重试运行 |
| POST | `/api/runs/{run_id}/review` | JWT | 人类审批 approved/rejected |
| GET | `/api/runs/{run_id}/phases` | JWT | 运行阶段轨迹 |
| POST | `/api/messages/{message_id}/vote` | JWT | 点赞/踩 |
| GET | `/api/messages/{message_id}/feedback` | JWT | 反馈聚合 |

### 设置、OCR、适配器与指标
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET/PUT | `/api/settings` | JWT | 运行时设置 |
| POST | `/api/ocr` | JWT | OCR（图片路径） |
| POST | `/api/ocr/base64` | JWT | OCR（base64） |
| GET | `/api/adapters` | JWT | CLI 适配器目录 |
| GET | `/api/agent-models` | JWT | 模型目录 |
| POST | `/api/agent-models/refresh` | JWT（管理员） | 刷新模型目录 |
| GET | `/api/metrics/latest` | JWT | 最新性能指标 |
| GET | `/api/preset-roles` | JWT | 预设角色 |

### 文件系统
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/fs/list?path=` | JWT | 浏览服务器目录 |
| POST | `/api/fs/mkdir` | JWT | 新建目录 |

### 营销 Self-Marketing
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET/POST | `/api/groups/{group_id}/marketing/campaigns` | JWT | 列表/创建 Campaign |
| GET | `/api/marketing/campaigns/{campaign_id}` | JWT | 详情 |
| POST | `/api/marketing/campaigns/{campaign_id}/revise` | JWT | 要求修改 |
| POST | `/api/marketing/campaigns/{campaign_id}/approve` | JWT | 批准 |
| GET | `/api/marketing/campaigns/{campaign_id}/export` | JWT | 导出 Markdown |

### 路线图、特性与编排
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/groups/{group_id}/roadmap` | JWT | 路线图列表 |
| POST | `/api/roadmap-items` | JWT | 新建条目 |
| PUT/DELETE | `/api/roadmap-items/{id}` | JWT | 更新/删除条目 |
| POST | `/api/roadmap-items/{id}/start` | JWT | 启动编排 |
| GET | `/api/groups/{group_id}/roadmap-orchestrations` | JWT | 编排列表 |
| POST | `/api/groups/{group_id}/features` | JWT | 新建 Feature |
| GET | `/api/groups/{group_id}/features` | JWT | Feature 列表 |
| PUT/DELETE | `/api/features/{id}` | JWT | 更新/删除 Feature |
| GET | `/api/features/{feature_id}/tasks` | JWT | 子任务列表 |
| POST | `/api/feature-tasks` | JWT | 新建子任务 |
| PUT/DELETE | `/api/feature-tasks/{id}` | JWT | 更新/删除子任务 |
| GET | `/api/groups/{group_id}/roadmap-state` | JWT | 聚合状态 |

### 版本、Wave 与 Ask
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/groups/{group_id}/version-board` | JWT | 版本板 |
| POST | `/api/project-versions` | JWT | 创建版本 |
| PUT | `/api/project-versions/{version_id}/roadmap` | JWT | 更新版本描述 |
| POST | `/api/project-versions/{version_id}/ask` | JWT | 进入 Ask |
| POST | `/api/project-versions/{version_id}/ask/cancel` | JWT | 取消 Ask |
| POST | `/api/project-versions/{version_id}/waves/approve` | JWT | 批准 Wave |
| POST | `/api/project-versions/{version_id}/play` | JWT | 播放版本 |
| POST | `/api/project-versions/{version_id}/pause` | JWT | 暂停版本 |
| POST | `/api/project-versions/{version_id}/release` | JWT | 发布版本 |
| POST | `/api/waves/{wave_id}/play` | JWT | 播放 Wave |
| POST | `/api/waves/{wave_id}/pause` | JWT | 暂停 Wave |
| POST | `/api/waves/{wave_id}/advance` | JWT | 推进 Wave |

### 日志、经验与运维
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET/DELETE | `/api/logs` | JWT | 查询/清空日志 |
| GET | `/api/logs/count` | JWT | 日志计数 |
| POST/GET | `/api/experiences` | JWT | 保存/查询经验 |
| DELETE | `/api/experiences/{id}` | JWT | 删除经验 |
| GET | `/api/ops/release-status` | JWT | 发布状态 |
| GET | `/api/ops/job` | JWT | Ops Job 状态 |
| POST | `/api/ops/test-gate` | JWT | 触发门禁 |
| POST | `/api/ops/deploy-canary` | JWT | 部署灰度 |

### 扩展与 A2A
| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET/POST | `/api/extensions/panellive/{*path}` | 同源反代 | PanelLive 反向代理 |
| POST | `/api/extensions/panellive/events` | X-Panellive-Token | PanelLive 事件上报 |
| POST | `/api/a2a/dispatch` | JWT | 外部 Agent A2A 派发 |

**章节来源**
- [docs/api-web.md:14-131](file://docs/api-web.md#L14-L131)
- [src/api-web.ts:105-603](file://src/api-web.ts#L105-L603)
- [docs/reference/ui-ux-redesign-brief.md:257-396](file://docs/reference/ui-ux-redesign-brief.md#L257-L396)

## WebSocket 实时事件
### 连接建立
- URL：`/ws?token=<JWT>`。
- 协议选择：HTTPS 页面使用 `wss`，HTTP 页面使用 `ws`。
- 鉴权：服务端从查询参数解析 JWT 并验证。
- 首次消息：
  - `presence_snapshot`：包含 `onlineUserIds`。
  - `heartbeat`：服务端周期性心跳。
- 客户端心跳：
  - 前端每 `WS_CLIENT_HEARTBEAT_MS` 发送一次心跳文本，服务端会回显 `heartbeat`。

### 事件格式
所有事件为 JSON 对象，关键字段包括：
- `kind`：事件类型。
- `groupId` / `group_id`：群组标识。
- `runId` / `run_id`：运行标识。
- `messageId` / `message_id`：消息标识。
- `delta`：流式增量内容。
- `status`：运行状态。
- `error`：错误信息。
- `channel`：thinking/artifact/final。
- `replace`：是否覆盖。
- `phase`：运行阶段。
- `elapsedMs` / `totalMs`：耗时。
- `seq`：序列号。
- `deltaCount` / `rssMib`：增量计数与内存。
- `userId` / `user_id`：用户标识。
- `online` / `onlineUserIds`：在线状态。

### 事件类型
| kind | 含义 |
|---|---|
| `message_created` | 新消息落地 |
| `message_delta` | 流式增量 |
| `run_status` | 运行状态变化 |
| `run_heartbeat` | 运行心跳 |
| `scheduler_error` | 调度错误 |
| `member_removed` | 成员被移除 |
| `presence` | 在线状态变化 |
| `presence_snapshot` | 在线快照 |
| `ws_reconnected` | 重连提示 |

```mermaid
sequenceDiagram
participant Client as "客户端"
participant WS as "WebSocket /ws"
participant Server as "web.rs 处理器"
participant Broadcast as "广播通道"
Client->>WS : 连接 ?token=JWT
WS->>Server : 解析 token 并验证
Server-->>Client : presence_snapshot
loop 心跳
Server->>Client : heartbeat
Client->>Server : heartbeat 文本
Server-->>Client : heartbeat 响应
end
Broadcast-->>Client : message_created / message_delta / run_status ...
```

**图表来源**
- [src/stubs/tauri-event.ts:63-80](file://src/stubs/tauri-event.ts#L63-L80)
- [src/stubs/tauri-event.ts:142-152](file://src/stubs/tauri-event.ts#L142-L152)
- [src-tauri/src/web.rs:710-800](file://src-tauri/src/web.rs#L710-L800)

**章节来源**
- [docs/reference/ui-ux-redesign-brief.md:398-415](file://docs/reference/ui-ux-redesign-brief.md#L398-L415)
- [src/stubs/tauri-event.ts:63-199](file://src/stubs/tauri-event.ts#L63-L199)
- [src-tauri/src/web.rs:710-800](file://src-tauri/src/web.rs#L710-L800)

## Tauri IPC 命令接口
桌面端通过 `invoke` 调用 Rust 命令，命令名多为 snake_case，参数为 camelCase。以下为常用命令类别与语义：

### 群组与成员
| 命令 | 参数 | 返回值 | 说明 |
|---|---|---|---|
| `bootstrap` | 无 | `{ groups }` | 拉取群组列表 |
| `get_group_state` | `{ groupId }` | `GroupState` | 获取群组状态 |
| `create_group` | `{ input }` | `GroupState` | 创建群组 |
| `add_member` | `{ input }` | `Member` | 添加成员 |
| `list_joinable_users` | `{ groupId }` | 用户列表 | 可加入用户 |
| `remove_member` | `{ groupId, memberId }` | void | 移除成员 |
| `set_admin` | `{ groupId, memberId }` | `GroupState` | 设置管理员 |
| `update_member_model_cmd` | `{ memberId, model }` | `Member` | 更新成员模型 |
| `update_group_workspace_cmd` | `{ groupId, workspacePath }` | `Group` | 更新群组工作区 |
| `update_member_workspace_cmd` | `{ memberId, workspacePath }` | `Member` | 更新成员工作区 |
| `get_group_announcement` | `{ groupId }` | `Group` | 获取群公告 |
| `set_group_announcement_cmd` | `{ groupId, announcement }` | `Group` | 设置群公告 |
| `set_group_archived_cmd` | `{ groupId, archived }` | `Group` | 归档群组 |

### 消息与运行
| 命令 | 参数 | 返回值 | 说明 |
|---|---|---|---|
| `send_message` | `{ groupId, senderMemberId, content, mentionMemberIds }` | 消息相关结果 | 发送消息并触发调度 |
| `list_messages_before` | `{ groupId, beforeCreatedAt, beforeId, limit }` | `MessagePage` | 历史消息分页 |
| `get_message_channel_part` | `{ groupId, messageId, channel }` | `MessageChannelPart` | 获取消息分段 |
| `cancel_run` | `{ runId }` | void | 取消运行 |
| `retry_run` | `{ runId }` | string | 重试运行 |
| `set_run_review` | `{ runId, decision }` | void | 人类审批 |
| `vote_message` | `{ messageId, memberId, vote }` | `MessageFeedback` | 点赞/踩 |
| `get_message_feedback` | `{ messageId, memberId }` | `MessageFeedback` | 反馈聚合 |
| `get_run_phases` | `{ runId }` | 阶段列表 | 运行阶段轨迹 |

### 设置、OCR、模型与运维
| 命令 | 参数 | 返回值 | 说明 |
|---|---|---|---|
| `get_runtime_settings` | 无 | `RuntimeSettings` | 获取运行时设置 |
| `update_runtime_settings` | `{ settings }` | `RuntimeSettings` | 更新运行时设置 |
| `ocr_image` | `{ imagePath }` | string | OCR 图片路径 |
| `ocr_image_base64` | `{ base64Data }` | string | OCR base64 |
| `get_preset_roles_command` | 无 | `PresetRole[]` | 预设角色 |
| `check_for_update` | `{ manifestUrl }` | `UpdateCheckResult` | 检查更新 |
| `download_update` | `{ url, expectedSha256 }` | string | 下载更新 |
| `exit_and_install` | `{ installerPath }` | void | 退出并安装 |
| `detect_agent` | `{ memberId }` | string | 检测 Agent |
| `ops_release_status` | 无 | `ReleaseStatus` | 发布状态 |
| `ops_job_status` | 无 | `OpsJobState` | Ops Job 状态 |
| `ops_run_test_gate` | 无 | void | 触发门禁 |
| `ops_deploy_canary` | 无 | void | 部署灰度 |

### PM、经验、日志与文件系统
| 命令 | 参数 | 返回值 | 说明 |
|---|---|---|---|
| `list_roadmap_items` | `{ groupId }` | `RoadmapItem[]` | 路线图列表 |
| `create_roadmap_item` | `{ input }` | `RoadmapItem` | 新建路线图项 |
| `update_roadmap_item` | `{ id, input }` | `RoadmapItem` | 更新路线图项 |
| `delete_roadmap_item` | `{ id }` | void | 删除路线图项 |
| `list_features` | `{ groupId }` | `Feature[]` | Feature 列表 |
| `create_feature` | `{ input }` | `Feature` | 新建 Feature |
| `update_feature` | `{ id, input }` | `Feature` | 更新 Feature |
| `delete_feature` | `{ id }` | void | 删除 Feature |
| `list_feature_tasks` | `{ featureId }` | `FeatureTask[]` | 子任务列表 |
| `create_feature_task` | `{ input }` | `FeatureTask` | 新建子任务 |
| `update_feature_task` | `{ id, input }` | `FeatureTask` | 更新子任务 |
| `delete_feature_task` | `{ id }` | void | 删除子任务 |
| `get_roadmap_state` | `{ groupId }` | `RoadmapState` | 聚合状态 |
| `save_experience` | `{ groupId, sourceMemberId, title, content, tags }` | string | 保存经验 |
| `query_experiences` | `{ groupId, query, limit }` | `Experience[]` | 查询经验 |
| `delete_experience` | `{ id }` | boolean | 删除经验 |
| `list_logs` | `{ limit, offset, level, source, since }` | `LogEntry[]` | 查询日志 |
| `count_logs` | `{ level, source }` | number | 日志计数 |
| `clear_logs` | 无 | void | 清空日志 |
| `list_server_dir` | `{ path }` | `DirListing` | 浏览服务器目录 |
| `create_server_dir` | `{ parent, name }` | string | 新建服务器目录 |

**章节来源**
- [src/api.ts:24-243](file://src/api.ts#L24-L243)
- [src/api-tauri.ts:13-181](file://src/api-tauri.ts#L13-L181)
- [src-tauri/src/commands/mod.rs:82-427](file://src-tauri/src/commands/mod.rs#L82-L427)
- [docs/reference/ui-ux-redesign-brief.md:417-446](file://docs/reference/ui-ux-redesign-brief.md#L417-L446)

## 错误处理、状态码与请求追踪
### HTTP 错误处理
前端 `api-web.ts` 对非 2xx 响应进行友好提示，并在 401 时清除本地 token 并触发未授权回调：
- 400：请求无效。
- 401：登录失效，重新登录。
- 403：没有权限。
- 404：资源不存在。
- 409：数据冲突。
- 422：数据格式不正确。
- 500：服务器错误。
- 502/503：服务暂时不可用。

### 后端鉴权错误
`web.rs` 的鉴权中间件对缺失或无效 JWT 返回 401；ACL 错误映射到 403；其他错误映射到 500。

### 请求追踪
每个 HTTP 请求生成 `X-Request-Id` 响应头，便于将 Web 请求与消息、运行日志关联。

```mermaid
flowchart TD
Start["HTTP 请求进入"] --> CheckToken["检查 Authorization 或 query token"]
CheckToken --> Valid{"JWT 有效？"}
Valid --> |否| Unauthorized["返回 401"]
Valid --> |是| Handle["执行业务处理器"]
Handle --> Success{"成功？"}
Success --> |否| MapError["映射错误状态码"]
Success --> |是| Response["返回 JSON"]
MapError --> Response
Response --> Trace["写入 X-Request-Id 并记录日志"]
```

**图表来源**
- [src/api-web.ts:85-103](file://src/api-web.ts#L85-L103)
- [src-tauri/src/web.rs:119-163](file://src-tauri/src/web.rs#L119-L163)

**章节来源**
- [src/api-web.ts:67-103](file://src/api-web.ts#L67-L103)
- [src-tauri/src/web.rs:119-163](file://src-tauri/src/web.rs#L119-L163)

## 客户端集成示例
### Web 登录与消息发送
- 登录：
  - 调用 `POST /api/auth/login`，携带用户名与密码。
  - 成功后保存返回的 `token` 到本地存储。
  - 后续请求自动附加 `Authorization: Bearer <token>`。
- 发消息：
  - 调用 `POST /api/messages`，携带 `groupId`、`senderMemberId`、`content`、`mentionMemberIds`。
  - 返回 `{ message, runIds }`，前端可据此显示消息与运行状态。

### WebSocket 连接
- 连接 `/ws?token=<JWT>`。
- 监听 `message_created`、`message_delta`、`run_status`、`presence`、`presence_snapshot`、`ws_reconnected`。
- 定期发送心跳以保持连接活跃。

### Tauri 桌面调用
- 调用 `invoke("send_message", { groupId, senderMemberId, content, mentionMemberIds })`。
- 调用 `invoke("get_runtime_settings")` 获取运行时设置。
- 调用 `invoke("list_logs", { limit, offset, level, source, since })` 查询日志。

**章节来源**
- [docs/reference/ui-ux-redesign-brief.md:450-489](file://docs/reference/ui-ux-redesign-brief.md#L450-L489)
- [src/api-web.ts:105-124](file://src/api-web.ts#L105-L124)
- [src/api-web.ts:237-246](file://src/api-web.ts#L237-L246)
- [src/api.ts:75-76](file://src/api.ts#L75-L76)

## 性能与速率限制建议
当前代码未实现统一的速率限制策略，但存在以下性能相关设计：
- WebSocket 广播通道容量为 256，客户端落后时会收到 `ws_reconnected` 提示。
- 心跳间隔由前端配置，服务端每 25 秒发送一次心跳。
- 指标接口 `/api/metrics/latest` 提供主进程 RSS/CPU，前端设置页每 5 秒拉取。
- 建议：
  - 对写操作接口增加限流，防止恶意刷接口。
  - 对 WebSocket 连接数做上限控制。
  - 对长耗时接口（如 `advance_goal`）增加超时与取消机制。
  - 对日志查询增加分页与时间范围限制。

**章节来源**
- [src-tauri/src/main_server.rs:67-96](file://src-tauri/src/main_server.rs#L67-L96)
- [src-tauri/src/web.rs:746-800](file://src-tauri/src/web.rs#L746-L800)
- [docs/reference/ui-ux-redesign-brief.md:280-290](file://docs/reference/ui-ux-redesign-brief.md#L280-L290)

## 故障排查指南
### 常见问题
- 401 未授权：
  - 检查是否携带有效 JWT。
  - 检查 localStorage 中的 `ohmyworkpanel_auth_token` 是否过期。
  - 检查 WebSocket URL 是否包含正确 token。
- 403 权限不足：
  - 检查当前用户是否为群成员或管理员。
  - 检查发送消息时 `senderMemberId` 是否属于当前用户。
- 409 冲突：
  - 用户名重复。
  - 成员已在本群。
  - 扩展未就绪。
- WebSocket 断连：
  - 检查网络与代理。
  - 检查心跳是否正常发送。
  - 关注 `ws_reconnected` 事件并触发全量刷新。

### 调试建议
- 查看 `X-Request-Id` 响应头，结合后端日志定位请求。
- 使用 `/api/logs` 查询日志，按级别、来源和时间过滤。
- 使用 `/api/metrics/latest` 观察服务性能。
- 对于 Agent 问题，检查 `detect_agent` 与模型目录刷新。

**章节来源**
- [src/api-web.ts:67-103](file://src/api-web.ts#L67-L103)
- [src-tauri/src/web.rs:182-193](file://src-tauri/src/web.rs#L182-L193)
- [src-tauri/src/web.rs:507-541](file://src-tauri/src/web.rs#L507-L541)

## 结论
Linlis Work Panel 的 API 体系以 Web 与桌面双模式为核心，通过统一的前端 API 适配层屏蔽底层差异。RESTful 接口覆盖群组、成员、消息、运行、设置、文件系统、营销、路线图、版本、日志与运维；WebSocket 提供实时事件；Tauri IPC 命令提供桌面端本地能力。认证基于 JWT，权限基于用户与群组 ACL。建议在现有基础上补充速率限制、更完善的错误码规范与版本兼容策略，以提升稳定性与可维护性。