# Tauri 命令开发

<cite>
**本文引用的文件**   
- [lib.rs](file://src-tauri/src/lib.rs)
- [Cargo.toml](file://src-tauri/Cargo.toml)
- [commands/mod.rs](file://src-tauri/src/commands/mod.rs)
- [commands/chat.rs](file://src-tauri/src/commands/chat.rs)
- [commands/members.rs](file://src-tauri/src/commands/members.rs)
- [commands/goals.rs](file://src-tauri/src/commands/goals.rs)
- [commands/workflow.rs](file://src-tauri/src/commands/workflow.rs)
- [models.rs](file://src-tauri/src/models.rs)
- [api.ts](file://src/api.ts)
- [api-tauri.ts](file://src/api-tauri.ts)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与并发特性](#性能与并发特性)
8. [认证、权限与输入验证](#认证权限与输入验证)
9. [错误处理与调试](#错误处理与调试)
10. [结论](#结论)
11. [附录：命令清单与调用约定](#附录命令清单与调用约定)

## 引言
本指南面向在 Tauri 桌面应用中开发命令（IPC）的工程师，结合当前仓库的实际实现，系统讲解前后端通信机制、命令处理器组织方式、参数与返回值序列化、异步命令模式、状态管理与资源清理、命令路由与分组、以及认证与权限校验的最佳实践。文档同时给出从简单 CRUD 到复杂业务编排的完整示例路径，帮助你在大型项目中稳定扩展命令体系。

## 项目结构
本项目采用“领域 + 命令”的组织方式：
- Rust 后端位于 `src-tauri`，使用 Tauri 2.x 构建桌面应用；命令按功能域拆分到 `src-tauri/src/commands` 下的多个模块。
- 前端位于 `src`，通过 `@tauri-apps/api/core` 的 `invoke` 调用命令；Tauri 构建时通过别名机制选择 `api.ts` 或 `api-web.ts`。
- 数据模型集中在 `src-tauri/src/models.rs`，统一使用驼峰命名序列化，保证前后端契约一致。

```mermaid
graph TB
FE["前端<br/>src/api.ts / src/api-tauri.ts"] --> IPC["Tauri invoke<br/>命令名称"]
IPC --> ROUTER["命令路由器<br/>lib.rs generate_handler"]
ROUTER --> CMD_MOD["命令模块聚合<br/>commands/mod.rs"]
CMD_MOD --> CMD_CHAT["聊天命令<br/>commands/chat.rs"]
CMD_MOD --> CMD_MEMBERS["成员命令<br/>commands/members.rs"]
CMD_MOD --> CMD_GOALS["目标命令<br/>commands/goals.rs"]
CMD_MOD --> CMD_WORKFLOW["版本工作流<br/>commands/workflow.rs"]
CMD_CHAT --> DB["SQLite 数据库<br/>rusqlite"]
CMD_MEMBERS --> DB
CMD_GOALS --> DB
CMD_WORKFLOW --> DB
CMD_CHAT --> EVENTS["事件总线<br/>AppHandle.emit"]
CMD_MEMBERS --> EVENTS
CMD_WORKFLOW --> EVENTS
```

**图表来源** 
- [lib.rs:64-190](file://src-tauri/src/lib.rs#L64-L190)
- [commands/mod.rs:1-40](file://src-tauri/src/commands/mod.rs#L1-L40)
- [commands/chat.rs:1-20](file://src-tauri/src/commands/chat.rs#L1-L20)
- [commands/members.rs:1-10](file://src-tauri/src/commands/members.rs#L1-L10)
- [commands/goals.rs:1-12](file://src-tauri/src/commands/goals.rs#L1-L12)
- [commands/workflow.rs:1-10](file://src-tauri/src/commands/workflow.rs#L1-L10)

**章节来源**
- [lib.rs:64-190](file://src-tauri/src/lib.rs#L64-L190)
- [Cargo.toml:1-48](file://src-tauri/Cargo.toml#L1-L48)

## 核心组件
- 应用状态 AppState：集中管理数据库路径、取消令牌集合、调度组集合、在线会话映射等全局共享状态。
- 命令路由器：通过 `tauri::generate_handler!` 注册所有命令入口，是前端 `invoke` 调用的唯一汇聚点。
- 命令模块聚合：`commands/mod.rs` 负责导入并重新导出各子模块命令，保持对外路径为 `commands::<name>`。
- 数据模型层：`models.rs` 定义统一的 DTO，统一使用 `#[serde(rename_all = "camelCase")]`，避免 snake_case 泄漏到前端。
- 前端 API 封装：`api.ts` 和 `api-tauri.ts` 将命令名与参数类型化封装，屏蔽平台差异。

**章节来源**
- [lib.rs:55-95](file://src-tauri/src/lib.rs#L55-L95)
- [lib.rs:97-190](file://src-tauri/src/lib.rs#L97-L190)
- [commands/mod.rs:1-40](file://src-tauri/src/commands/mod.rs#L1-L40)
- [models.rs:1-12](file://src-tauri/src/models.rs#L1-L12)
- [api.ts:1-20](file://src/api.ts#L1-L20)
- [api-tauri.ts:1-15](file://src/api-tauri.ts#L1-L15)

## 架构总览
下图展示一次典型命令调用流程：前端发起 `invoke`，Tauri 路由分发到具体命令函数，命令函数进行参数校验、权限检查、数据库操作，并通过事件总线向前端推送实时状态。

```mermaid
sequenceDiagram
participant FE as "前端"
participant Tauri as "Tauri 运行时"
participant Router as "命令路由器"
participant ChatCmd as "send_message 命令"
participant DB as "数据库"
participant Events as "事件总线"
FE->>Tauri : invoke("send_message", payload)
Tauri->>Router : 解析命令名
Router->>ChatCmd : 调用 send_message
ChatCmd->>DB : 校验发送者、写入消息、插入提及
ChatCmd->>Events : emit("chat-event", message_created)
ChatCmd-->>Router : 返回 SendResult
Router-->>Tauri : 序列化响应
Tauri-->>FE : Promise.resolve(SendResult)
Events-->>FE : 实时事件 chat-event
```

**图表来源**
- [lib.rs:97-190](file://src-tauri/src/lib.rs#L97-L190)
- [commands/chat.rs:42-206](file://src-tauri/src/commands/chat.rs#L42-L206)

## 详细组件分析

### 命令定义规范与参数传递
- 命令函数以 `#[tauri::command]` 标注，参数由 Tauri 自动反序列化为 Rust 类型。
- 复杂对象（如 `CreateGroupInput`、`AddMemberInput`、`RuntimeSettings`）通过 `serde` 进行 JSON 序列化/反序列化，字段名统一为驼峰。
- 可选参数使用 `Option<T>`，默认值通过 `default` 属性或函数提供。
- 前端通过 `invoke<Type>("cmd_name", { ... })` 调用，类型由 TS 接口约束。

```mermaid
classDiagram
class CreateGroupInput {
+string name
+string workspacePath
+string ownerName
+string[] presetRoles
+string groupKind
}
class AddMemberInput {
+string groupId
+string kind
+string displayName
+string roleDescription
+string avatarColor
+string adapter
+string executablePath
+string connecterBaseUrl
+string connecterEnv
+string connecterGroupRef
+string connecterTargetSubjectId
+string connecterBearer
+string chatbotProvider
+string apiKey
+string apiUrl
+string model
+string loginUsername
+string loginPassword
+string existingAuthUserId
+boolean invite
}
class RuntimeSettings {
+number maxConcurrentRuns
+number runTimeoutSeconds
+number contextMessageLimit
+number chatContextMessageLimit
+number maxDelegationDepth
+boolean heartbeatAuto
+number heartbeatFocusSeconds
+number heartbeatBackgroundSeconds
}
```

**图表来源**
- [models.rs:163-210](file://src-tauri/src/models.rs#L163-L210)
- [models.rs:279-296](file://src-tauri/src/models.rs#L279-L296)

**章节来源**
- [models.rs:163-210](file://src-tauri/src/models.rs#L163-L210)
- [models.rs:279-296](file://src-tauri/src/models.rs#L279-L296)
- [api.ts:37-50](file://src/api.ts#L37-L50)
- [api-tauri.ts:20-33](file://src/api-tauri.ts#L20-L33)

### 返回值处理与错误传播
- 命令函数返回 `AppResult<T>`，即 `Result<T, String>`，错误以字符串形式传播到前端。
- 成功路径返回结构化 DTO（如 `SendResult`、`GroupState`），失败路径返回错误信息。
- 前端通过 Promise 捕获异常，建议对错误信息进行用户友好提示。

```mermaid
flowchart TD
Start(["命令入口"]) --> Validate["参数校验"]
Validate --> Valid{"校验通过?"}
Valid --> |否| ErrReturn["返回 AppResult 错误"]
Valid --> |是| Business["执行业务逻辑"]
Business --> Success["返回 AppResult 成功结果"]
ErrReturn --> End(["结束"])
Success --> End
```

**图表来源**
- [commands/mod.rs:99-144](file://src-tauri/src/commands/mod.rs#L99-L144)
- [commands/chat.rs:42-54](file://src-tauri/src/commands/chat.rs#L42-L54)

**章节来源**
- [db.rs:12-12](file://src-tauri/src/db.rs#L12-L12)
- [commands/mod.rs:99-144](file://src-tauri/src/commands/mod.rs#L99-L144)
- [commands/chat.rs:42-54](file://src-tauri/src/commands/chat.rs#L42-L54)

### 异步命令与状态管理
- 异步命令使用 `async fn`，适合 I/O 密集操作（如网络请求、长任务）。
- 共享状态通过 `State<'_, AppState>` 注入，包含数据库路径、取消令牌、调度组、在线会话等。
- 取消机制：通过 `cancellations: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>` 存储运行任务的取消标志，支持远程取消与本地中断。

```mermaid
classDiagram
class AppState {
+PathBuf db_path
+Mutex~HashMap~String, AtomicBool~~ cancellations
+Mutex~HashSet~String~~ scheduling_groups
+Mutex~HashMap~String, i64~~ live_sessions
}
class CancelToken {
+bool is_cancelled()
+void set_cancelled()
}
AppState --> CancelToken : "管理运行任务取消标志"
```

**图表来源**
- [lib.rs:55-61](file://src-tauri/src/lib.rs#L55-L61)
- [commands/chat.rs:208-262](file://src-tauri/src/commands/chat.rs#L208-L262)

**章节来源**
- [lib.rs:55-61](file://src-tauri/src/lib.rs#L55-L61)
- [commands/chat.rs:208-262](file://src-tauri/src/commands/chat.rs#L208-L262)

### 命令路由与分组管理
- 所有命令在 `lib.rs` 中通过 `generate_handler!` 集中注册，便于统一管理。
- 命令按功能域拆分为子模块（如 `chat.rs`、`members.rs`、`goals.rs`、`workflow.rs`），由 `commands/mod.rs` 统一 re-export。
- 大型项目建议继续按领域拆分命令模块，并在 `mod.rs` 中按模块分组注释，提升可维护性。

```mermaid
graph LR
REG["lib.rs 注册"] --> MOD["commands/mod.rs 聚合"]
MOD --> CHAT["chat.rs"]
MOD --> MEM["members.rs"]
MOD --> GOAL["goals.rs"]
MOD --> WF["workflow.rs"]
```

**图表来源**
- [lib.rs:97-190](file://src-tauri/src/lib.rs#L97-L190)
- [commands/mod.rs:21-40](file://src-tauri/src/commands/mod.rs#L21-L40)

**章节来源**
- [lib.rs:97-190](file://src-tauri/src/lib.rs#L97-L190)
- [commands/mod.rs:21-40](file://src-tauri/src/commands/mod.rs#L21-L40)

### 认证检查、权限验证与输入验证最佳实践
- 桌面模式不强制 JWT 登录，但命令内部仍可进行成员身份校验（如发送者是否属于群）。
- 权限控制：例如版本管理仅允许群主或管理员执行，通过 `require_desktop_version_manager` 统一校验。
- 输入验证：对必填字段、枚举值、范围限制等进行前置校验，失败直接返回错误。

```mermaid
flowchart TD
A["收到命令请求"] --> B["解析并校验参数"]
B --> C{"参数有效?"}
C --> |否| E["返回参数错误"]
C --> |是| D["执行权限检查"]
D --> F{"权限通过?"}
F --> |否| G["返回权限错误"]
F --> |是| H["执行业务逻辑"]
H --> I["返回成功结果"]
```

**图表来源**
- [commands/chat.rs:42-67](file://src-tauri/src/commands/chat.rs#L42-L67)
- [commands/workflow.rs:31-32](file://src-tauri/src/commands/workflow.rs#L31-L32)
- [commands/mod.rs:332-353](file://src-tauri/src/commands/mod.rs#L332-L353)

**章节来源**
- [commands/chat.rs:42-67](file://src-tauri/src/commands/chat.rs#L42-L67)
- [commands/workflow.rs:31-32](file://src-tauri/src/commands/workflow.rs#L31-L32)
- [commands/mod.rs:332-353](file://src-tauri/src/commands/mod.rs#L332-L353)

### 完整命令开发示例

#### 简单 CRUD：创建群组
- 前端调用 `create_group`，传入 `CreateGroupInput`。
- 后端校验名称、所有者、工作区路径，创建群组与初始成员，必要时初始化系统 Agent。
- 返回 `GroupState`，前端渲染群组详情。

**章节来源**
- [commands/mod.rs:146-196](file://src-tauri/src/commands/mod.rs#L146-L196)
- [api.ts:37-41](file://src/api.ts#L37-L41)

#### 复杂业务：发送消息并触发 Agent
- 前端调用 `send_message`，传入群组、发送者、内容、提及列表。
- 后端校验发送者、写入消息、处理斜杠命令、解析目标 Agent、创建任务运行、广播事件、调度后续处理。
- 返回 `SendResult`，包含消息与任务 ID 列表。

```mermaid
sequenceDiagram
participant FE as "前端"
participant Cmd as "send_message"
participant DB as "数据库"
participant EV as "事件总线"
participant SCH as "调度器"
FE->>Cmd : 调用 send_message
Cmd->>DB : 校验发送者、写入消息
Cmd->>DB : 插入提及
Cmd->>DB : 解析目标 Agent
Cmd->>DB : 创建任务运行
Cmd->>EV : 广播 message_created
Cmd->>SCH : 调度群组处理
Cmd-->>FE : 返回 SendResult
```

**图表来源**
- [commands/chat.rs:42-206](file://src-tauri/src/commands/chat.rs#L42-L206)

**章节来源**
- [commands/chat.rs:42-206](file://src-tauri/src/commands/chat.rs#L42-L206)
- [api.ts:75-76](file://src/api.ts#L75-L76)

#### 生命周期管理：暂停/恢复/发布版本
- 前端调用 `pause_version`、`play_version`、`release_version` 等命令。
- 后端校验权限、更新版本状态、触发工作流事件。
- 返回版本对象或状态，前端更新 UI。

**章节来源**
- [commands/workflow.rs:163-222](file://src-tauri/src/commands/workflow.rs#L163-L222)
- [api.ts:193-198](file://src/api.ts#L193-L198)

## 依赖关系分析
- 命令模块依赖 `db`、`models`、`scheduler`、`event_sender` 等核心库。
- 前端 API 依赖 `@tauri-apps/api/core` 的 `invoke`，并通过类型约束确保参数与返回值一致性。
- 构建配置通过 `Cargo.toml` 启用 `gui` 特性，加载 Tauri 插件与构建脚本。

```mermaid
graph TB
CMD["命令模块"] --> DB["数据库层"]
CMD --> MODELS["数据模型"]
CMD --> SCHED["调度器"]
CMD --> EVENTS["事件发送器"]
FE["前端 API"] --> INV["Tauri invoke"]
INV --> CMD
```

**图表来源**
- [commands/mod.rs:1-20](file://src-tauri/src/commands/mod.rs#L1-L20)
- [api.ts:1-12](file://src/api.ts#L1-L12)
- [Cargo.toml:20-37](file://src-tauri/Cargo.toml#L20-L37)

**章节来源**
- [commands/mod.rs:1-20](file://src-tauri/src/commands/mod.rs#L1-L20)
- [api.ts:1-12](file://src/api.ts#L1-L12)
- [Cargo.toml:20-37](file://src-tauri/Cargo.toml#L20-L37)

## 性能与并发特性
- 异步命令避免阻塞主线程，适合 I/O 操作。
- 长时间运行的任务（如目标推进）使用 `spawn_blocking` 在后台线程池执行，避免占用异步运行时。
- 取消令牌支持快速中断正在运行的任务，减少资源浪费。

**章节来源**
- [commands/goals.rs:72-109](file://src-tauri/src/commands/goals.rs#L72-L109)
- [commands/chat.rs:208-262](file://src-tauri/src/commands/chat.rs#L208-L262)

## 认证、权限与输入验证
- 桌面模式不强制登录，但命令内部仍需校验成员身份与权限。
- 权限校验函数（如 `require_desktop_version_manager`）集中管理访问控制逻辑。
- 输入验证覆盖必填字段、枚举值、数值范围等，失败立即返回错误。

**章节来源**
- [commands/chat.rs:42-67](file://src-tauri/src/commands/chat.rs#L42-L67)
- [commands/workflow.rs:31-32](file://src-tauri/src/commands/workflow.rs#L31-L32)
- [commands/mod.rs:332-353](file://src-tauri/src/commands/mod.rs#L332-L353)

## 错误处理与调试
- 所有命令返回 `AppResult<T>`，错误以字符串形式传播。
- 建议在命令入口处记录关键参数与错误信息，便于问题定位。
- 前端应捕获 Promise 异常并显示用户友好的错误提示。

**章节来源**
- [db.rs:12-12](file://src-tauri/src/db.rs#L12-L12)
- [commands/mod.rs:99-144](file://src-tauri/src/commands/mod.rs#L99-L144)

## 结论
本指南基于仓库实际代码，总结了 Tauri 命令开发的完整实践：从命令定义、参数序列化、异步处理、状态管理、权限校验到错误处理。通过模块化组织与统一的数据模型，项目能够稳定扩展命令体系，支撑从简单 CRUD 到复杂业务编排的多场景需求。

## 附录：命令清单与调用约定
- 命令名称多为 `snake_case`，前端 `api.ts` 已封装调用。
- 参数与返回值遵循驼峰命名，由 `models.rs` 中的 DTO 统一约束。
- 完整命令清单见参考文档，涵盖群组、成员、消息、版本、营销、日志、目标等领域。

**章节来源**
- [docs/reference/ui-ux-redesign-brief.md:417-448](file://docs/reference/ui-ux-redesign-brief.md#L417-L448)
- [api.ts:29-243](file://src/api.ts#L29-L243)