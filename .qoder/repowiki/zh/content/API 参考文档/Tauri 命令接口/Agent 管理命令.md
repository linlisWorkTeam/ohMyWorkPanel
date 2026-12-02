# Agent 管理命令

<cite>
**本文引用的文件**   
- [src-tauri/src/commands/agents.rs](file://src-tauri/src/commands/agents.rs)
- [src-tauri/src/commands/mod.rs](file://src-tauri/src/commands/mod.rs)
- [src-tauri/src/agents/mod.rs](file://src-tauri/src/agents/mod.rs)
- [src-tauri/src/agents/adapters/mod.rs](file://src-tauri/src/agents/adapters/mod.rs)
- [src-tauri/src/agents/adapters/manifest.rs](file://src-tauri/src/agents/adapters/manifest.rs)
- [src-tauri/src/agents/model_catalog.rs](file://src-tauri/src/agents/model_catalog.rs)
- [src-tauri/src/agents/agent_config.rs](file://src-tauri/src/agents/agent_config.rs)
- [src/App.tsx](file://src/App.tsx)
- [src/api-tauri.ts](file://src/api-tauri.ts)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与可靠性](#性能与可靠性)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)

## 引言
本文面向 Tauri 后端与前端开发者，系统化说明 Agent 管理相关的 IPC 命令、适配器发现机制、模型目录管理与配置验证逻辑。重点覆盖：
- Agent 注册、检测、状态更新等生命周期接口规范
- 适配器清单（Manifest）与内置适配器的发现、参数展开与执行
- 模型目录的静态列表与 Cursor 动态同步
- Agent 配置一键导入/导出、环境自检与 CLI 自动安装
- 状态监控、超时控制、错误恢复与可观测性建议

## 项目结构
Agent 相关代码主要分布在 Rust 后端模块中：
- `src-tauri/src/commands/agents.rs`：对外暴露的 Tauri 命令入口
- `src-tauri/src/agents/adapters/`：适配器实现、清单解析、流式事件解析
- `src-tauri/src/agents/model_catalog.rs`：模型目录缓存与 Cursor 动态同步
- `src-tauri/src/agents/agent_config.rs`：Agent 配置包、导入/导出、环境自检、CLI 自动安装
- `src-tauri/src/commands/mod.rs`：命令模块聚合与公共工具函数

```mermaid
graph TB
Frontend["前端应用<br/>src/App.tsx"] --> ApiTauri["Tauri API 调用层<br/>src/api-tauri.ts"]
ApiTauri --> CommandsMod["命令聚合层<br/>src-tauri/src/commands/mod.rs"]
CommandsMod --> AgentsCmd["Agent 命令<br/>src-tauri/src/commands/agents.rs"]
AgentsCmd --> AdaptersMod["适配器运行时<br/>src-tauri/src/agents/adapters/mod.rs"]
AgentsCmd --> Manifest["适配器清单<br/>src-tauri/src/agents/adapters/manifest.rs"]
AgentsCmd --> ModelCatalog["模型目录<br/>src-tauri/src/agents/model_catalog.rs"]
AgentsCmd --> AgentConfig["Agent 配置<br/>src-tauri/src/agents/agent_config.rs"]
```

**图表来源**
- [src-tauri/src/commands/mod.rs:24-40](file://src-tauri/src/commands/mod.rs#L24-L40)
- [src-tauri/src/commands/agents.rs:1-121](file://src-tauri/src/commands/agents.rs#L1-L121)
- [src-tauri/src/agents/adapters/mod.rs:1-179](file://src-tauri/src/agents/adapters/mod.rs#L1-L179)
- [src-tauri/src/agents/adapters/manifest.rs:1-543](file://src-tauri/src/agents/adapters/manifest.rs#L1-L543)
- [src-tauri/src/agents/model_catalog.rs:1-304](file://src-tauri/src/agents/model_catalog.rs#L1-L304)
- [src-tauri/src/agents/agent_config.rs:1-800](file://src-tauri/src/agents/agent_config.rs#L1-L800)

**章节来源**
- [src-tauri/src/commands/mod.rs:24-40](file://src-tauri/src/commands/mod.rs#L24-L40)
- [src-tauri/src/agents/mod.rs:1-6](file://src-tauri/src/agents/mod.rs#L1-L6)

## 核心组件
本节聚焦 Agent 管理的核心能力与边界：
- 命令入口：`detect_agent`、`ocr_image`、`ocr_image_base64`、`get_preset_roles_command`、`set_member_api_key`、`set_member_api_url`
- 适配器系统：内置适配器枚举、候选可执行文件查找、参数构建、流式输出解析
- 清单系统：`.adapter.json` 解析、校验、参数展开、目录扫描与目录表
- 模型目录：静态模型 + Cursor 动态同步，带缓存与定时刷新
- 配置管理：Bundle 结构、导出/导入、环境自检、CLI 自动安装

**章节来源**
- [src-tauri/src/commands/agents.rs:7-121](file://src-tauri/src/commands/agents.rs#L7-L121)
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/manifest.rs:26-56](file://src-tauri/src/agents/adapters/manifest.rs#L26-L56)
- [src-tauri/src/agents/model_catalog.rs:13-21](file://src-tauri/src/agents/model_catalog.rs#L13-L21)
- [src-tauri/src/agents/agent_config.rs:30-49](file://src-tauri/src/agents/agent_config.rs#L30-L49)

## 架构总览
Agent 管理在 Tauri 中的整体交互如下：

```mermaid
sequenceDiagram
participant UI as "前端界面"
participant API as "Tauri API 封装"
participant CMD as "命令层 agents.rs"
participant ADP as "适配器运行时 adapters/mod.rs"
participant MAN as "清单 manifest.rs"
participant MC as "模型目录 model_catalog.rs"
participant CFG as "配置 agent_config.rs"
UI->>API : 调用 detect_agent / set_member_api_key / get_preset_roles_command
API->>CMD : invoke("detect_agent", ...)
CMD->>MAN : resolve_adapter(adapter_id)
MAN-->>CMD : SpawnSpec(内置或清单)
CMD->>ADP : run_streaming(...)
ADP->>ADP : 启动子进程、读取 stdout/stderr
ADP-->>CMD : 返回会话 ID 或错误
CMD-->>API : 返回状态字符串
API-->>UI : 渲染检测结果
UI->>API : 调用模型目录查询
API->>MC : catalog_response()
MC-->>API : 适配器模型映射
API-->>UI : 展示模型列表
UI->>API : 调用配置导入/导出
API->>CFG : import()/build_bundle()
CFG-->>API : ImportReport / Bundle
API-->>UI : 显示步骤报告或下载配置包
```

**图表来源**
- [src-tauri/src/commands/agents.rs:7-121](file://src-tauri/src/commands/agents.rs#L7-L121)
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/adapters/manifest.rs:268-409](file://src-tauri/src/agents/adapters/manifest.rs#L268-L409)
- [src-tauri/src/agents/model_catalog.rs:201-267](file://src-tauri/src/agents/model_catalog.rs#L201-L267)
- [src-tauri/src/agents/agent_config.rs:287-544](file://src-tauri/src/agents/agent_config.rs#L287-L544)

## 详细组件分析

### Agent 生命周期命令
当前命令集中在成员级检测与环境设置，未直接提供“启动/停止/重启”命令；生命周期由上层调度器与聊天命令驱动，Agent 命令负责状态探测与配置修正。

- `detect_agent(member_id)`
  - 功能：根据成员配置的 adapter 与 executable_path 判断运行态，并回写 `runtime_status`
  - 分支：
    - `connecter_remote`：校验远程连接配置，标记为 `ready`
    - `mock`：内置模拟适配器，标记为 `ready`
    - 其他 CLI 适配器：通过 `--version` 探测可执行文件可用性
  - 结果：返回 `"ready"` 或 `"unavailable"`

- `ocr_image(image_path)` / `ocr_image_base64(base64_data)`
  - 功能：对图片路径或 base64 数据进行 OCR 识别，返回文本

- `get_preset_roles_command()`
  - 功能：返回预设角色列表，用于创建群组时自动生成 Agent 成员

- `set_member_api_key(member_id, api_key)`
  - 功能：设置成员的 API Key，受 `system_locked` 保护

- `set_member_api_url(member_id, api_url)`
  - 功能：设置成员的 API URL，包含 URL 格式校验

```mermaid
flowchart TD
Start(["调用 detect_agent"]) --> ReadDB["读取成员配置<br/>adapter + executable_path"]
ReadDB --> CheckRemote{"是否 connecter_remote?"}
CheckRemote --> |是| ValidateRemote["校验远程配置"]
ValidateRemote --> MarkReady["写入 runtime_status=ready"]
MarkReady --> ReturnReady["返回 ready"]
CheckRemote --> |否| CheckBuiltin{"是否 mock?"}
CheckBuiltin --> |是| MarkReady
CheckBuiltin --> |否| ResolveExe["解析可执行文件"]
ResolveExe --> VersionCheck["执行 --version 探测"]
VersionCheck --> Status{"是否成功?"}
Status --> |是| MarkReady
Status --> |否| MarkUnavailable["写入 runtime_status=unavailable"]
MarkUnavailable --> ReturnUnavail["返回 unavailable"]
```

**图表来源**
- [src-tauri/src/commands/agents.rs:7-65](file://src-tauri/src/commands/agents.rs#L7-L65)

**章节来源**
- [src-tauri/src/commands/agents.rs:7-121](file://src-tauri/src/commands/agents.rs#L7-L121)

### 适配器发现与执行
适配器分为两类：
- 内置适配器：`AdapterKind` 枚举定义 mock/codex/claude-code/opencode/openclaw/cursor/dsh
- 清单适配器：通过 `.adapter.json` 声明式配置，支持参数占位符 `{prompt}`、`{model}`、`{session}`

关键能力：
- 候选可执行文件查找：优先 PATH，Windows 额外检查 npm 全局路径
- 参数构建：按适配器类型生成命令行参数
- 流式输出解析：统一解析 JSONL/plain/Cursor stream-json 事件
- 子进程运行：带超时、取消、stderr 收集、OpenClaw stderr 恢复

```mermaid
classDiagram
class AdapterKind {
+parse(s) Result
+as_str() string
+candidate_executables() string[]
+resolve_executable(configured) string
+build_args(prompt, session_id, model) string[]
+parse_event(line) ParsedEvent
}
class SpawnSpec {
+id() string
+builtin_kind() AdapterKind?
+build_args(prompt, session_id, model) string[]
+parse_event(line) ParsedEvent
+resolve_executable(configured) string
+timeout_secs(fallback) u64
}
class AdapterManifest {
+id string
+display_name string
+executables string[]
+args string[]
+stream StreamDialect
+resume_flag string?
+model_flag string?
+timeout_secs u64?
}
AdapterKind <|-- SpawnSpec : "Builtin"
AdapterManifest <|-- SpawnSpec : "Manifest"
```

**图表来源**
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/manifest.rs:26-56](file://src-tauri/src/agents/adapters/manifest.rs#L26-L56)

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/manifest.rs:98-139](file://src-tauri/src/agents/adapters/manifest.rs#L98-L139)
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)

### 模型目录管理
模型目录由两部分组成：
- 静态模型：各适配器预定义的模型列表
- 动态模型：Cursor 通过 `cursor-agent --list-models` 动态拉取，带缓存与定时刷新

关键行为：
- `catalog_response()`：合并静态模型与 Cursor 动态模型
- `refresh_cursor_blocking()`：并发安全刷新，避免重复调用
- `start_cursor_model_sync_loop()`：后台定时刷新，可通过环境变量关闭

```mermaid
flowchart TD
Start(["请求模型目录"]) --> CheckCache{"Cursor 缓存有效?"}
CheckCache --> |是| ReturnCached["返回缓存模型"]
CheckCache --> |否| RunList["执行 cursor-agent --list-models"]
RunList --> ParseOutput["解析模型 ID 列表"]
ParseOutput --> UpdateCache["更新缓存与时间戳"]
UpdateCache --> ReturnFresh["返回最新模型"]
```

**图表来源**
- [src-tauri/src/agents/model_catalog.rs:201-267](file://src-tauri/src/agents/model_catalog.rs#L201-L267)

**章节来源**
- [src-tauri/src/agents/model_catalog.rs:13-21](file://src-tauri/src/agents/model_catalog.rs#L13-L21)
- [src-tauri/src/agents/model_catalog.rs:68-155](file://src-tauri/src/agents/model_catalog.rs#L68-L155)
- [src-tauri/src/agents/model_catalog.rs:201-267](file://src-tauri/src/agents/model_catalog.rs#L201-L267)

### Agent 配置与导入导出
配置包结构 `AgentConfigBundle` 支持多适配器配置、成员覆盖、通用文件逃生口与自动安装清单。

核心流程：
- `build_bundle(db_path, include_secrets)`：从环境与数据库组装配置包
- `import(db_path, bundle, auto_install, overwrite)`：分步应用配置、同步成员、持久化、自动安装 CLI
- `redact_bundle(bundle)`：脱敏敏感字段
- `apply_codex/apply_claude/apply_cursor/apply_files`：分别写入对应配置文件
- `provision_agents(conn, bundle)`：仅更新既有成员，跳过系统锁定

```mermaid
flowchart TD
Start(["导入配置包"]) --> ValidateSchema{"schemaVersion 兼容?"}
ValidateSchema --> |否| ErrVersion["返回版本错误"]
ValidateSchema --> |是| CheckNode["检查 Node.js"]
CheckNode --> ApplyConfigs["应用 Codex/Claude/Cursor/files 配置"]
ApplyConfigs --> ProvisionAgents["同步 Agent 成员"]
ProvisionAgents --> Persist["持久化配置到数据库"]
Persist --> AutoInstall{"需要自动安装 CLI?"}
AutoInstall --> |是| InstallCLI["尝试安装缺失 CLI"]
AutoInstall --> |否| Done["完成"]
InstallCLI --> Report["生成 ImportReport"]
Report --> Done
```

**图表来源**
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)

**章节来源**
- [src-tauri/src/agents/agent_config.rs:30-49](file://src-tauri/src/agents/agent_config.rs#L30-L49)
- [src-tauri/src/agents/agent_config.rs:287-378](file://src-tauri/src/agents/agent_config.rs#L287-L378)
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)
- [src-tauri/src/agents/agent_config.rs:575-777](file://src-tauri/src/agents/agent_config.rs#L575-L777)

## 依赖关系分析
命令层与子系统之间的依赖如下：

```mermaid
graph LR
AgentsCmd["commands/agents.rs"] --> DB["数据库访问"]
AgentsCmd --> AdaptersMod["adapters/mod.rs"]
AgentsCmd --> Manifest["adapters/manifest.rs"]
AgentsCmd --> ModelCatalog["model_catalog.rs"]
AgentsCmd --> AgentConfig["agent_config.rs"]
AdaptersMod --> Manifest
AdaptersMod --> Parse["事件解析 parse.rs"]
```

**图表来源**
- [src-tauri/src/commands/agents.rs:1-121](file://src-tauri/src/commands/agents.rs#L1-L121)
- [src-tauri/src/agents/adapters/mod.rs:1-179](file://src-tauri/src/agents/adapters/mod.rs#L1-L179)
- [src-tauri/src/agents/adapters/manifest.rs:1-543](file://src-tauri/src/agents/adapters/manifest.rs#L1-L543)

**章节来源**
- [src-tauri/src/commands/mod.rs:24-40](file://src-tauri/src/commands/mod.rs#L24-L40)
- [src-tauri/src/agents/mod.rs:1-6](file://src-tauri/src/agents/mod.rs#L1-L6)

## 性能与可靠性
- 适配器执行超时：默认由清单或内置适配器决定，防止长时间阻塞
- 子进程资源清理：stdout/stderr 异步读取，异常退出时捕获 stderr 摘要
- 模型目录缓存：避免频繁调用外部 CLI，支持定时刷新
- 配置写入备份：所有配置文件写入前自动备份，支持幂等覆盖策略
- 错误提示优化：Codex/OpenClaw 等适配器有专门失败信息提取与清洗逻辑

[本节为通用性能讨论，不直接分析具体文件]

## 故障排查指南
常见错误与定位方式：
- `detect_agent` 返回 `unavailable`：检查 PATH 中是否存在可执行文件，或是否正确配置 `executable_path`
- 适配器执行失败：查看 stderr 摘要，注意 OpenClaw 可能将 JSON 输出到 stderr
- 模型目录为空：确认 `cursor-agent` 可执行文件存在且能正常执行 `--list-models`
- 配置导入失败：检查 `ImportReport.steps` 中的错误步骤，确认 Node.js 与 CLI 安装状态
- 成员 API Key/URL 设置失败：确认成员未被 `system_locked` 保护，URL 格式合法

**章节来源**
- [src-tauri/src/commands/agents.rs:7-121](file://src-tauri/src/commands/agents.rs#L7-L121)
- [src-tauri/src/agents/adapters/mod.rs:538-562](file://src-tauri/src/agents/adapters/mod.rs#L538-L562)
- [src-tauri/src/agents/model_catalog.rs:110-155](file://src-tauri/src/agents/model_catalog.rs#L110-L155)
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)

## 结论
Agent 管理命令围绕“检测、配置、执行”三大核心能力展开。当前命令层提供成员级检测与配置修正，生命周期管理由上层调度器与聊天命令协同完成。适配器系统与清单机制提供了高度可扩展的执行框架，模型目录与配置包机制则提升了用户体验与运维效率。建议在后续迭代中补充显式的启动/停止/重启命令，并增强状态监控与指标上报能力。