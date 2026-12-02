# Agent 配置管理

<cite>
**本文引用的文件**   
- [agent_config.rs](file://src-tauri/src/agents/agent_config.rs)
- [model_catalog.rs](file://src-tauri/src/agents/model_catalog.rs)
- [mod.rs（agents）](file://src-tauri/src/agents/mod.rs)
- [models.rs（适配器模型表）](file://src-tauri/src/agents/adapters/models.rs)
- [manifest.rs（适配器清单）](file://src-tauri/src/agents/adapters/manifest.rs)
- [web.rs（Web API 路由）](file://src-tauri/src/web.rs)
- [AgentConfigView.tsx（前端配置页）](file://src/agents/AgentConfigView.tsx)
- [adaptersCatalog.ts（前端适配器目录）](file://src/agents/adaptersCatalog.ts)
- [agentModels.ts（前端模型目录）](file://src/agents/agentModels.ts)
- [cursor-model-catalog-sync.md（设计记录）](file://docs/epitaph/2026-08-15-cursor-model-catalog-sync.md)
- [agent-config-one-click-import.md（一键导入规范）](file://docs/superpowers/specs/2026-08-18-agent-config-one-click-import.md)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构定位](#项目结构定位)
3. [核心数据结构：AgentConfigBundle 与相关类型](#核心数据结构agentconfigbundle-与相关类型)
4. [配置导出、导入与启动重放](#配置导出导入与启动重放)
5. [模型目录管理 model_catalog](#模型目录管理-model_catalog)
6. [前端适配器目录与模型目录同步](#前端适配器目录与模型目录同步)
7. [配置热重载与迁移策略](#配置热重载与迁移策略)
8. [安全考虑、敏感信息处理与权限控制](#安全考虑敏感信息处理与权限控制)
9. [依赖关系分析](#依赖关系分析)
10. [性能与可靠性特征](#性能与可靠性特征)
11. [故障排查指南](#故障排查指南)
12. [最佳实践与模板建议](#最佳实践与模板建议)
13. [结论](#结论)

## 引言
本文件面向 Agent 配置管理子系统，重点解释以下能力：
- `AgentConfigBundle` 等配置数据结构的设计、默认值、验证与安全脱敏。
- 配置包的导出、导入、成员同步、持久化与启动自动重放。
- 模型目录 `model_catalog` 的实现：静态模型表、Cursor CLI 动态发现、缓存与定时刷新。
- 前端适配器目录与模型目录的合并、覆盖与回退机制。
- 配置热重载、版本迁移、权限控制与安全边界。

该子系统同时涉及后端 Rust 实现与前端 TypeScript 展示层，因此文档会分别说明后端数据流、前端状态叠加以及两者之间的接口契约。

## 项目结构定位
Agent 配置管理主要位于 Tauri 后端模块 `src-tauri/src/agents`，并配合前端页面与工具模块：
- 后端核心：`agent_config.rs`、`model_catalog.rs`、`adapters/models.rs`、`adapters/manifest.rs`。
- Web API 暴露：`web.rs` 中的管理员接口。
- 前端展示：`src/agents/AgentConfigView.tsx`、`src/agents/adaptersCatalog.ts`、`src/agents/agentModels.ts`。
- 设计与验收文档：`docs/superpowers/specs/2026-08-18-agent-config-one-click-import.md`、`docs/epitaph/2026-08-15-cursor-model-catalog-sync.md`。

```mermaid
graph TB
FE_Config["前端 Agent 配置页<br/>AgentConfigView.tsx"] --> API_Status["后端 Agent 配置状态 API"]
FE_Models["前端模型目录<br/>agentModels.ts"] --> API_Models["后端模型目录 API"]
API_Status --> Backend_Config["后端 Agent 配置逻辑<br/>agent_config.rs"]
API_Models --> Backend_Catalog["后端模型目录<br/>model_catalog.rs"]
Backend_Catalog --> Static_Models["静态模型表<br/>adapters/models.rs"]
Backend_Config --> DB["本地 SQLite 设置与成员表"]
Backend_Config --> HomeFiles["用户家目录配置文件<br/>~/.codex / ~/.claude / ~/.cursor"]
```

**图表来源**
- [agent_config.rs:1-1354](file://src-tauri/src/agents/agent_config.rs#L1-L1354)
- [model_catalog.rs:1-304](file://src-tauri/src/agents/model_catalog.rs#L1-L304)
- [models.rs（适配器模型表）:1-34](file://src-tauri/src/agents/adapters/models.rs#L1-L34)
- [web.rs:1610-1646](file://src-tauri/src/web.rs#L1610-L1646)
- [AgentConfigView.tsx:39-158](file://src/agents/AgentConfigView.tsx#L39-L158)
- [agentModels.ts:1-79](file://src/agents/agentModels.ts#L1-L79)

**章节来源**
- [mod.rs（agents）:1-6](file://src-tauri/src/agents/mod.rs#L1-L6)
- [agent-config-one-click-import.md:73-113](file://docs/superpowers/specs/2026-08-18-agent-config-one-click-import.md#L73-L113)

## 核心数据结构：AgentConfigBundle 与相关类型
`AgentConfigBundle` 是 Agent 配置包的核心载体，采用可扩展、增量兼容的 schema 设计：
- `schemaVersion`：配置包版本，用于向后兼容和升级校验。
- `exportedAt/exportedBy/source`：导出元数据，便于审计与来源追踪。
- `codex/claude/cursor/opencode`：各适配器的结构化配置段。
- `files`：通用逃生口，支持任意 home-relative 路径的文件写入。
- `agents`：成员级覆盖，按 adapter/displayName/memberId 匹配更新。
- `autoInstall`：希望自动安装的 CLI 列表。

### 关键类型职责
| 类型 | 职责 | 默认值或约束 |
|---|---|---|
| `AgentConfigBundle` | 配置包根对象 | 使用 `default` 填充 schemaVersion、source、各配置段默认值 |
| `CodexConfig` | Codex 基础 URL、模型、API Key、认证模式 | 默认启用代理 base_url 与默认模型 |
| `ClaudeConfig` | Claude Code 基础 URL、认证 Token、模型 | 默认空字段，按需写入 settings.json env |
| `CursorConfig` | Cursor executable、CLI 配置、MCP 配置 | 可原样合并到 `.cursor/cli-config.json` 与 `.cursor/mcp.json` |
| `OpenCodeConfig` | OpenCode 模型与 API Key | 默认空字段 |
| `AgentProfilePatch` | 成员级 patch：adapter、displayName、memberId、model、apiKey、executable | 可选字段序列化时跳过空值 |
| `AgentProfileRow` | 数据库中的成员行：adapter、model、executablePath、apiKeySet、systemLocked | 由数据库查询返回 |
| `ImportReport` | 导入结果报告：ok、steps、installed、missing、warnings | 步骤状态为 ok/warn/err |
| `AgentEnvStatus` | 环境自检状态：Node、shim、CLI、密钥、配置落点、effective bundle | 脱敏后的 effective 供前端展示 |

### 默认值与反序列化行为
- 所有配置段使用 `#[serde(default)]`，缺失字段不会导致解析失败。
- `schemaVersion` 在导入时若为 0 会被升级到当前版本；大于当前版本则直接拒绝。
- `files` 支持字符串或 JSON 值：字符串按原始文本写入，JSON 值美化后写入。

```mermaid
classDiagram
class AgentConfigBundle {
+u32 schemaVersion
+Option~i64~ exportedAt
+Option~String~ exportedBy
+Option~String~ source
+CodexConfig codex
+ClaudeConfig claude
+CursorConfig cursor
+OpenCodeConfig opencode
+Map~String,Value~ files
+Vec~AgentProfilePatch~ agents
+Vec~String~ autoInstall
}
class CodexConfig {
+bool enabled
+Option~String~ baseUrl
+Option~String~ model
+Option~String~ apiKey
+Option~String~ authMode
}
class ClaudeConfig {
+bool enabled
+Option~String~ baseUrl
+Option~String~ authToken
+Option~String~ model
}
class CursorConfig {
+bool enabled
+Option~String~ executable
+Option~String~ model
+Option~Value~ cliConfig
+Option~Value~ mcp
}
class OpenCodeConfig {
+bool enabled
+Option~String~ model
+Option~String~ apiKey
}
class AgentProfilePatch {
+String adapter
+Option~String~ displayName
+Option~String~ memberId
+Option~String~ model
+Option~String~ apiKey
+Option~String~ executable
}
AgentConfigBundle --> CodexConfig
AgentConfigBundle --> ClaudeConfig
AgentConfigBundle --> CursorConfig
AgentConfigBundle --> OpenCodeConfig
AgentConfigBundle --> AgentProfilePatch
```

**图表来源**
- [agent_config.rs:30-143](file://src-tauri/src/agents/agent_config.rs#L30-L143)

**章节来源**
- [agent_config.rs:23-143](file://src-tauri/src/agents/agent_config.rs#L23-L143)
- [agent_config.rs:546-550](file://src-tauri/src/agents/agent_config.rs#L546-L550)

## 配置导出、导入与启动重放
### 导出流程
导出函数 `build_bundle` 从系统环境与数据库中构建配置包：
1. 读取 Codex 密钥、base_url、默认模型。
2. 读取 Claude settings.json 中的 env 字段。
3. 检测 Cursor 可执行文件，并读取 `.cursor/cli-config.json` 与 `.cursor/mcp.json`。
4. 遍历 `agent_profiles`，生成成员级 patch。
5. 根据是否包含密钥决定是否对 bundle 进行脱敏。

导出 API 仅管理员可调，且默认导出不含密钥；显式开启时才携带密钥。

### 导入流程
导入函数 `import` 执行以下步骤：
1. 校验 schemaVersion。
2. 检查 Node.js 是否存在。
3. 依次应用 Codex、Claude、Cursor、通用 files 配置。
4. 同步成员配置到数据库。
5. 持久化 bundle、导入时间戳、自动重放开关。
6. 根据 `autoInstall` 尝试安装缺失 CLI。
7. 返回 `ImportReport`，包含步骤、已安装、缺失、警告。

```mermaid
flowchart TD
Start(["开始导入"]) --> CheckSchema["校验 schemaVersion"]
CheckSchema --> SchemaOk{"版本允许？"}
SchemaOk --> |否| ReturnErr["返回错误报告"]
SchemaOk --> |是| CheckNode["检查 Node.js"]
CheckNode --> ApplyConfigs["应用 Codex/Claude/Cursor/files 配置"]
ApplyConfigs --> SyncAgents["同步成员配置"]
SyncAgents --> Persist["持久化 bundle 与导入时间"]
Persist --> AutoInstall["自动安装缺失 CLI"]
AutoInstall --> Report["生成 ImportReport"]
Report --> End(["结束"])
```

**图表来源**
- [agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)

### 启动自动重放
`auto_apply_on_startup` 在面板启动时幂等补写缺失配置：
- 读取持久化的 bundle。
- 如果启用了自动重放，则调用 apply_* 函数，但强制 `overwrite=false`。
- 不重装 CLI，只补写 home 相对文件。

这保证了新增用户无需重新 vibecoding，也能获得基本可用的 Agent 环境。

**章节来源**
- [agent_config.rs:287-378](file://src-tauri/src/agents/agent_config.rs#L287-L378)
- [agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)
- [agent_config.rs:1197-1218](file://src-tauri/src/agents/agent_config.rs#L1197-L1218)

## 模型目录管理 model_catalog
`model_catalog` 负责提供运行时模型目录，当前以 Cursor CLI 动态发现为主，其他适配器使用静态模型表。

### 核心组件
- `CursorCache`：进程内缓存，保存模型列表、同步时间、来源、刷新锁。
- `refresh_cursor_blocking`：调用 `cursor-agent --list-models`，解析输出，更新缓存。
- `catalog_response`：组装各适配器模型列表，返回给前端。
- `start_cursor_model_sync_loop`：后台任务，启动时刷一次，之后按间隔刷新。

### 同步策略
- 默认同步间隔为 6 小时，可通过环境变量 `OHMYWORKPANEL_CURSOR_MODEL_SYNC_SECS` 调整。
- 设置为 0 表示禁用周期性同步。
- 最小间隔限制为 60 秒，防止频繁刷新。
- 并发刷新通过 `refreshing` 标志合并重复请求。
- CLI 超时时间为 45 秒，失败时回退到静态模型。

```mermaid
sequenceDiagram
participant Server as "后端服务"
participant Catalog as "model_catalog"
participant Cache as "CursorCache"
participant CLI as "cursor-agent"
Server->>Catalog : start_cursor_model_sync_loop()
Catalog->>Catalog : refresh_cursor_blocking()
Catalog->>Cache : 加锁并标记 refreshing=true
Catalog->>CLI : 执行 --list-models
CLI-->>Catalog : 输出模型列表
Catalog->>Cache : 更新 models/synced_at/source
Catalog->>Cache : 解锁
Catalog->>Server : 日志成功或失败
loop 周期刷新
Catalog->>Catalog : 等待间隔
Catalog->>CLI : 再次执行 --list-models
end
```

**图表来源**
- [model_catalog.rs:157-184](file://src-tauri/src/agents/model_catalog.rs#L157-L184)
- [model_catalog.rs:241-267](file://src-tauri/src/agents/model_catalog.rs#L241-L267)

### 静态模型回退
当 Cursor CLI 不可用或解析结果为空时，`catalog_response` 会使用 `adapters/models.rs` 中的静态模型作为 fallback。其他适配器如 codex、claude-code、opencode、openclaw、mock 等也使用静态模型。

**章节来源**
- [model_catalog.rs:1-304](file://src-tauri/src/agents/model_catalog.rs#L1-L304)
- [models.rs（适配器模型表）:1-34](file://src-tauri/src/agents/adapters/models.rs#L1-L34)

## 前端适配器目录与模型目录同步
### 适配器目录
前端 `adaptersCatalog.ts` 定义了本地适配器选项，并在远程列表不可用时使用 `FALLBACK_CLI_ADAPTERS`。它还支持将 `connecter-remote` 适配器始终追加到列表中。

### 模型目录
前端 `agentModels.ts` 维护静态模型表，并通过 `applyAgentModelsPayload` 接收后端返回的动态模型覆盖。当前只有非空 live 列表才会覆盖静态列表，确保即使后端刷新失败也不会清空下拉。

```mermaid
flowchart TD
FE_Load["前端加载"] --> FetchRemote["获取远程适配器与模型"]
FetchRemote --> MergeAdapters["合并适配器目录<br/>adaptersCatalog.ts"]
FetchRemote --> OverlayModels["覆盖模型目录<br/>agentModels.ts"]
OverlayModels --> UseStatic["无 live 时使用静态模型"]
MergeAdapters --> RenderUI["渲染 UI 选择器"]
UseStatic --> RenderUI
```

**图表来源**
- [adaptersCatalog.ts:1-59](file://src/agents/adaptersCatalog.ts#L1-L59)
- [agentModels.ts:1-79](file://src/agents/agentModels.ts#L1-L79)

**章节来源**
- [adaptersCatalog.ts:1-59](file://src/agents/adaptersCatalog.ts#L1-L59)
- [agentModels.ts:1-79](file://src/agents/agentModels.ts#L1-L79)

## 配置热重载与迁移策略
### 热重载
当前配置管理未实现真正的“热重载”语义，而是通过以下方式实现近似效果：
- 导入后立即持久化 bundle 与导入时间戳。
- 启动时自动重放缺失配置。
- 前端通过 `status` API 实时查看有效配置与导入状态。

如果需要更细粒度的热重载，可在未来扩展：
- 监听配置文件变更事件。
- 在内存中重建 bundle 并广播配置变更事件。
- 前端订阅配置变更并刷新 UI。

### 迁移策略
配置包通过 `schemaVersion` 实现迁移：
- 导入时若 `schemaVersion=0`，自动升级到当前版本。
- 若 `schemaVersion > SCHEMA_VERSION`，拒绝导入并提示升级面板。
- 未来新增字段应使用 `Option` 与 `default`，保证旧包仍可反序列化。

**章节来源**
- [agent_config.rs:393-411](file://src-tauri/src/agents/agent_config.rs#L393-L411)
- [agent_config.rs:1197-1218](file://src-tauri/src/agents/agent_config.rs#L1197-L1218)

## 安全考虑、敏感信息处理与权限控制
### 敏感信息脱敏
- `redact_bundle` 清除 `codex.api_key`、`claude.auth_token`、`opencode.api_key` 及成员级 `api_key`。
- `redact_claude` 对 Claude token 进行部分掩码显示。
- 导出 API 默认不包含密钥，除非显式开启。

### 路径安全
- `safe_join` 拒绝绝对路径、`..`、空路径，防止路径穿越攻击。
- 所有 home-relative 文件写入前都会经过安全拼接。

### 权限控制
- Agent 配置相关 API 仅管理员可调。
- 成员级 patch 会跳过 `system_locked` 的成员。
- 数据库操作通过 `require_admin` 与 ACL 错误映射保护。

```mermaid
flowchart TD
UserRequest["用户请求"] --> AdminCheck{"管理员权限？"}
AdminCheck --> |否| Deny["拒绝访问"]
AdminCheck --> |是| Redact["脱敏敏感字段"]
Redact --> SafeJoin["安全路径拼接"]
SafeJoin --> WriteFile["写入配置文件"]
WriteFile --> Backup["备份原有文件"]
Backup --> Success["返回成功报告"]
```

**图表来源**
- [agent_config.rs:228-259](file://src-tauri/src/agents/agent_config.rs#L228-L259)
- [agent_config.rs:264-283](file://src-tauri/src/agents/agent_config.rs#L264-L283)
- [web.rs:1617-1636](file://src-tauri/src/web.rs#L1617-L1636)

**章节来源**
- [agent_config.rs:228-283](file://src-tauri/src/agents/agent_config.rs#L228-L283)
- [web.rs:1617-1636](file://src-tauri/src/web.rs#L1617-L1636)

## 依赖关系分析
Agent 配置管理与模型目录的依赖关系如下：

```mermaid
graph LR
AgentConfig["agent_config.rs"] --> DB["数据库操作"]
AgentConfig --> Adapters["adapters/*"]
ModelCatalog["model_catalog.rs"] --> StaticModels["adapters/models.rs"]
ModelCatalog --> Manifest["adapters/manifest.rs"]
WebAPI["web.rs"] --> AgentConfig
WebAPI --> ModelCatalog
Frontend["前端模块"] --> WebAPI
```

**图表来源**
- [agent_config.rs:1-1354](file://src-tauri/src/agents/agent_config.rs#L1-L1354)
- [model_catalog.rs:1-304](file://src-tauri/src/agents/model_catalog.rs#L1-L304)
- [web.rs:1610-1646](file://src-tauri/src/web.rs#L1610-L1646)

**章节来源**
- [mod.rs（agents）:1-6](file://src-tauri/src/agents/mod.rs#L1-L6)

## 性能与可靠性特征
- 模型目录刷新使用进程内缓存，避免每次请求都调用 CLI。
- 并发刷新通过 `refreshing` 标志合并重复请求，减少资源竞争。
- CLI 调用设置超时，防止长时间阻塞。
- 启动时异步刷新模型列表，不影响主线程启动。
- 配置导入逐文件记录状态，部分失败不影响整体导入。

## 故障排查指南
### 常见问题
| 问题 | 可能原因 | 排查建议 |
|---|---|---|
| 导入失败 | schemaVersion 过高 | 升级面板后再导入 |
| CLI 未找到 | Node.js 未安装或 PATH 配置错误 | 检查 Node.js 安装与 PATH |
| Cursor 模型为空 | CLI 不可用或输出解析失败 | 检查 `cursor-agent --list-models` 输出 |
| 配置未生效 | overwrite=false 且文件已存在 | 检查导入报告中的步骤状态 |
| 密钥未写入 | 包中未包含密钥或未开启 includeSecrets | 重新导出包含密钥的包 |

### 调试技巧
- 使用 `GET /api/agent-config/status` 查看环境自检结果。
- 检查 `~/.codex/auth.json`、`~/.claude/settings.json`、`~/.cursor/cli-config.json` 是否被正确写入。
- 查看后端日志中 `model_catalog` 相关输出，确认模型刷新状态。

**章节来源**
- [agent_config.rs:1096-1186](file://src-tauri/src/agents/agent_config.rs#L1096-L1186)
- [model_catalog.rs:110-155](file://src-tauri/src/agents/model_catalog.rs#L110-L155)

## 最佳实践与模板建议
### 配置模板
建议使用以下结构组织配置包：
- 明确设置 `schemaVersion`。
- 为每个适配器设置 `enabled` 标志。
- 使用 `agents` 字段精确覆盖成员配置。
- 使用 `files` 字段写入未知 CLI 的配置。
- 谨慎使用 `autoInstall`，仅在必要时勾选。

### 验证规则示例
- 所有必填字段应有默认值或可选包装。
- 路径字段必须经过 `safe_join` 验证。
- 密钥字段在导出时必须脱敏。
- schemaVersion 必须小于等于当前版本。

### 安全最佳实践
- 默认导出不包含密钥。
- 所有配置 API 仅管理员可调。
- 配置文件写入前备份原文件。
- 避免直接拼接用户输入的路径。

**章节来源**
- [agent_config.rs:287-378](file://src-tauri/src/agents/agent_config.rs#L287-L378)
- [agent_config.rs:228-259](file://src-tauri/src/agents/agent_config.rs#L228-L259)

## 结论
Agent 配置管理系统通过结构化配置包、安全的文件写入、成员级覆盖、启动自动重放、模型目录动态发现与前端覆盖机制，实现了开箱即用、可扩展、可审计的 Agent 环境管理能力。未来可进一步扩展：
- 支持更多适配器的 live 模型同步。
- 实现真正的配置热重载。
- 增加配置变更审计日志。
- 提供更丰富的配置迁移工具。