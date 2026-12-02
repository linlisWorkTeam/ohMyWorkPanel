# Agent 适配器系统

<cite>
**本文引用的文件**   
- [src-tauri/src/agents/mod.rs](file://src-tauri/src/agents/mod.rs)
- [src-tauri/src/agents/adapters/mod.rs](file://src-tauri/src/agents/adapters/mod.rs)
- [src-tauri/src/agents/adapters/manifest.rs](file://src-tauri/src/agents/adapters/manifest.rs)
- [src-tauri/src/agents/adapters/models.rs](file://src-tauri/src/agents/adapters/models.rs)
- [src-tauri/src/agents/adapters/codex.rs](file://src-tauri/src/agents/adapters/codex.rs)
- [src-tauri/src/agents/adapters/claude.rs](file://src-tauri/src/agents/adapters/claude.rs)
- [src-tauri/src/agents/adapters/cursor.rs](file://src-tauri/src/agents/adapters/cursor.rs)
- [src-tauri/src/agents/adapters/opencode.rs](file://src-tauri/src/agents/adapters/opencode.rs)
- [src-tauri/src/agents/adapters/openclaw.rs](file://src-tauri/src/agents/adapters/openclaw.rs)
- [src-tauri/src/agents/adapters/dsh.rs](file://src-tauri/src/agents/adapters/dsh.rs)
- [src-tauri/src/agents/adapters/mock.rs](file://src-tauri/src/agents/adapters/mock.rs)
- [src-tauri/src/agents/adapters/chatbot.rs](file://src-tauri/src/agents/adapters/chatbot.rs)
- [src-tauri/src/agents/agent_config.rs](file://src-tauri/src/agents/agent_config.rs)
- [src-tauri/src/agents/model_catalog.rs](file://src-tauri/src/agents/model_catalog.rs)
</cite>

## 目录
1. [简介](#简介)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与可靠性](#性能与可靠性)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：自定义适配器开发指南](#附录自定义适配器开发指南)

## 简介
本文件系统性梳理 Agent 适配器系统的架构与实现，重点覆盖以下方面：
- 适配器模式的设计与统一入口（内置适配器、清单式动态加载）
- 配置体系（AgentConfigBundle、成员级覆盖、一键导入导出）
- 模型目录管理（静态目录 + Cursor 动态同步）
- 任务执行流程（进程启动、流式事件解析、结果回调、超时与取消）
- 错误处理与重试策略（CLI 失败提示、OpenClaw stderr 恢复、Codex 错误提示）
- Tauri 命令层集成方式与性能优化建议
- 自定义适配器模板与测试方法

## 项目结构
Agent 子系统位于 Rust 后端 src-tauri/src/agents 下，分为三层：
- 适配层 adapters：定义统一接口、内置适配器实现、清单式动态加载、模型目录
- 配置层 agent_config：配置包结构、导入导出、环境自检、自动安装 CLI
- 目录层 model_catalog：Cursor 模型列表动态同步与其他适配器的静态目录

```mermaid
graph TB
subgraph "agents"
A_mod["mod.rs<br/>模块入口"]
A_adapters["adapters/mod.rs<br/>统一运行器与内置适配器枚举"]
A_manifest["adapters/manifest.rs<br/>清单式适配器发现与参数展开"]
A_models["adapters/models.rs<br/>静态模型目录"]
A_codex["adapters/codex.rs"]
A_claude["adapters/claude.rs"]
A_cursor["adapters/cursor.rs"]
A_opencode["adapters/opencode.rs"]
A_openclaw["adapters/openclaw.rs"]
A_dsh["adapters/dsh.rs"]
A_mock["adapters/mock.rs"]
A_chatbot["adapters/chatbot.rs"]
A_agent_config["agent_config.rs<br/>配置包/导入导出/自动安装"]
A_model_catalog["model_catalog.rs<br/>Cursor 模型目录同步"]
end
A_mod --> A_adapters
A_adapters --> A_manifest
A_adapters --> A_models
A_adapters --> A_codex
A_adapters --> A_claude
A_adapters --> A_cursor
A_adapters --> A_opencode
A_adapters --> A_openclaw
A_adapters --> A_dsh
A_adapters --> A_mock
A_adapters --> A_chatbot
A_agent_config --> A_adapters
A_model_catalog --> A_models
```

**图示来源**
- [src-tauri/src/agents/mod.rs:1-6](file://src-tauri/src/agents/mod.rs#L1-L6)
- [src-tauri/src/agents/adapters/mod.rs:1-32](file://src-tauri/src/agents/adapters/mod.rs#L1-L32)
- [src-tauri/src/agents/adapters/manifest.rs:1-56](file://src-tauri/src/agents/adapters/manifest.rs#L1-L56)
- [src-tauri/src/agents/adapters/models.rs:1-44](file://src-tauri/src/agents/adapters/models.rs#L1-L44)
- [src-tauri/src/agents/agent_config.rs:1-49](file://src-tauri/src/agents/agent_config.rs#L1-L49)
- [src-tauri/src/agents/model_catalog.rs:1-21](file://src-tauri/src/agents/model_catalog.rs#L1-L21)

**章节来源**
- [src-tauri/src/agents/mod.rs:1-6](file://src-tauri/src/agents/mod.rs#L1-L6)

## 核心组件
- 适配器类型与统一运行器
  - AdapterKind：内置适配器枚举（mock、codex、claude-code、opencode、openclaw、cursor、dsh），提供可执行文件候选名、参数构建、事件解析。
  - run_streaming：通用进程启动、标准输出/错误流读取、流式事件分发、超时与取消、会话 ID 捕获、失败信息格式化。
- 清单式动态加载
  - SpawnSpec：统一抽象“内置适配器”或“清单适配器”，对外暴露 build_args、parse_event、resolve_executable、timeout_secs 等能力。
  - manifest.rs：扫描 OHMYWORKPANEL_ADAPTER_ROOTS/OHMYWORKPANEL_ROOT/adapters 下的 *.adapter.json，校验并缓存，支持 {prompt}/{model}/{session} 占位符展开。
- 配置体系
  - AgentConfigBundle：包含 codex/claude/cursor/opencode/files/agents/auto_install 等字段；支持导出、脱敏、导入、持久化、自动安装缺失 CLI。
- 模型目录
  - models.rs：各适配器静态模型列表。
  - model_catalog.rs：Cursor 模型通过 cursor-agent --list-models 动态拉取，带缓存与定时刷新；其他适配器使用静态目录。

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/adapters/manifest.rs:52-56](file://src-tauri/src/agents/adapters/manifest.rs#L52-L56)
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)
- [src-tauri/src/agents/adapters/manifest.rs:201-248](file://src-tauri/src/agents/adapters/manifest.rs#L201-L248)
- [src-tauri/src/agents/adapters/manifest.rs:268-320](file://src-tauri/src/agents/adapters/manifest.rs#L268-L320)
- [src-tauri/src/agents/adapters/manifest.rs:342-410](file://src-tauri/src/agents/adapters/manifest.rs#L342-L410)
- [src-tauri/src/agents/agent_config.rs:28-49](file://src-tauri/src/agents/agent_config.rs#L28-L49)
- [src-tauri/src/agents/adapters/models.rs:1-44](file://src-tauri/src/agents/adapters/models.rs#L1-L44)
- [src-tauri/src/agents/model_catalog.rs:13-21](file://src-tauri/src/agents/model_catalog.rs#L13-L21)

## 架构总览
下图展示从上层调用到具体适配器执行的端到端流程，包括参数构建、进程启动、流式事件解析与最终结果聚合。

```mermaid
sequenceDiagram
participant Caller as "调用方(命令层/业务层)"
participant Spec as "SpawnSpec(清单/内置)"
participant Runner as "run_streaming(统一运行器)"
participant Proc as "外部进程(CLI)"
participant Parser as "事件解析(parse_agent_event)"
participant CB as "on_delta(回调)"
Caller->>Spec : resolve_adapter(name)
Spec-->>Caller : SpawnSpec(id, kind)
Caller->>Runner : run_streaming(spec, executable, workspace, prompt, session_id, model, timeout, token, api_key, on_delta)
Runner->>Proc : spawn(executable, args=build_args(...))
loop 读取 stdout/stderr
Proc-->>Runner : 行/块数据
Runner->>Parser : parse_event(line)
Parser-->>Runner : ParsedEvent(channel,text,mode,session_id)
Runner->>CB : on_delta(channel, text, replace)
end
Runner-->>Caller : Ok(session_id?) 或 Err(失败信息)
```

**图示来源**
- [src-tauri/src/agents/adapters/manifest.rs:268-295](file://src-tauri/src/agents/adapters/manifest.rs#L268-L295)
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/adapters/mod.rs:175-178](file://src-tauri/src/agents/adapters/mod.rs#L175-L178)

## 详细组件分析

### 适配器接口与内置实现
AdapterKind 定义了所有内置适配器的统一行为：
- 可执行文件候选名与默认值
- 命令行参数构建（build_args）
- 事件解析（parse_event）
- 可执行文件路径解析（resolve_executable）

```mermaid
classDiagram
class AdapterKind {
+parse(s) Result
+as_str() str
+candidate_executables() []str
+default_executable() Option<str>
+resolve_executable(configured) Result<str>
+build_args(prompt, session_id, model) []str
+parse_event(line) ParsedEvent
}
class SpawnSpec {
<<enum>>
+id() str
+builtin_kind() Option<AdapterKind>
+persists_session() bool
+timeout_secs(fallback) u64
+build_args(prompt, session_id, model) []str
+parse_event(line) ParsedEvent
+resolve_executable(configured) Result<str>
}
AdapterKind <.. SpawnSpec : "Builtin"
```

**图示来源**
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/manifest.rs:342-410](file://src-tauri/src/agents/adapters/manifest.rs#L342-L410)

#### 内置适配器参数构建要点
- Codex：默认走本地 shim（deepseek-v4-flash），支持 native_auth 模式复用 CLI 登录态。
- Claude Code：stream-json 输出格式，可选 --model。
- Cursor：支持 --resume 会话恢复、--model、partial output。
- OpenCode：run ... --format json，可选 --model。
- OpenClaw：agent --message/--json，支持 --session-id。
- Dsh：headless profile，忽略 session/model。
- Mock：无参数，用于 UI 冒烟测试。

**章节来源**
- [src-tauri/src/agents/adapters/codex.rs:83-132](file://src-tauri/src/agents/adapters/codex.rs#L83-L132)
- [src-tauri/src/agents/adapters/claude.rs:1-18](file://src-tauri/src/agents/adapters/claude.rs#L1-L18)
- [src-tauri/src/agents/adapters/cursor.rs:1-27](file://src-tauri/src/agents/adapters/cursor.rs#L1-L27)
- [src-tauri/src/agents/adapters/opencode.rs:1-17](file://src-tauri/src/agents/adapters/opencode.rs#L1-L17)
- [src-tauri/src/agents/adapters/openclaw.rs:1-59](file://src-tauri/src/agents/adapters/openclaw.rs#L1-L59)
- [src-tauri/src/agents/adapters/dsh.rs:1-41](file://src-tauri/src/agents/adapters/dsh.rs#L1-L41)
- [src-tauri/src/agents/adapters/mock.rs:1-9](file://src-tauri/src/agents/adapters/mock.rs#L1-L9)

### 动态加载机制（清单式适配器）
清单适配器通过 *.adapter.json 声明：
- id、display_name、executables、args、stream、resume_flag、model_flag、timeout_secs
- 安全校验：拒绝 shell argv、要求 {prompt} 独立元素、限制占位符位置
- 环境变量根目录扫描：OHMYWORKPANEL_ADAPTER_ROOTS、OHMYWORKPANEL_ROOT/adapters
- 参数展开：{prompt}/{model}/{session}，以及 model_flag/resume_flag 的插入逻辑

```mermaid
flowchart TD
Start(["加载清单"]) --> Scan["扫描 OHMYWORKPANEL_ADAPTER_ROOTS / ROOT/adapters"]
Scan --> Parse["解析 *.adapter.json"]
Parse --> Validate{"校验通过?"}
Validate --> |否| Error["返回错误(非法id/shell argv/占位符问题)"]
Validate --> |是| Cache["写入内存表(MANIFESTS)"]
Cache --> Resolve["resolve_adapter(name)"]
Resolve --> Match{"匹配清单?"}
Match --> |是| Manifest["SpawnSpec::Manifest"]
Match --> |否| Builtin["AdapterKind::parse -> SpawnSpec::Builtin"]
Manifest --> Args["expand_args(args, {prompt}/{model}/{session})"]
Builtin --> Args
Args --> Run["统一运行器启动进程"]
```

**图示来源**
- [src-tauri/src/agents/adapters/manifest.rs:98-129](file://src-tauri/src/agents/adapters/manifest.rs#L98-L129)
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)
- [src-tauri/src/agents/adapters/manifest.rs:201-248](file://src-tauri/src/agents/adapters/manifest.rs#L201-L248)
- [src-tauri/src/agents/adapters/manifest.rs:268-295](file://src-tauri/src/agents/adapters/manifest.rs#L268-L295)

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:98-129](file://src-tauri/src/agents/adapters/manifest.rs#L98-L129)
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)
- [src-tauri/src/agents/adapters/manifest.rs:201-248](file://src-tauri/src/agents/adapters/manifest.rs#L201-L248)
- [src-tauri/src/agents/adapters/manifest.rs:268-320](file://src-tauri/src/agents/adapters/manifest.rs#L268-L320)

### 配置体系（AgentConfigBundle）
AgentConfigBundle 是一键迁移与部署的核心数据结构：
- 字段：schema_version、exported_at/exported_by/source、codex/claude/cursor/opencode/files/agents/auto_install
- 成员级覆盖 agents：按 adapter/displayName/memberId 精确 patch model/executable/api_key
- 导入流程：Node.js 前置检查 → 写 home 配置（Codex/Claude/Cursor/通用 files）→ 同步成员 → 持久化 → 自动安装缺失 CLI
- 安全：safe_join 防路径穿越、backup_file 备份、redact_bundle 脱敏密钥

```mermaid
flowchart TD
IStart(["import(db_path, bundle, auto_install, overwrite)"]) --> CheckNode["检测 Node.js"]
CheckNode --> WriteCfg["应用 home 配置<br/>Codex/Claude/Cursor/files"]
WriteCfg --> SyncAgents["同步成员(agent_profiles)"]
SyncAgents --> Persist["持久化配置(JSON+时间戳)"]
Persist --> AutoInstall["自动安装缺失 CLI"]
AutoInstall --> Report["生成 ImportReport(ok/steps/warnings)"]
```

**图示来源**
- [src-tauri/src/agents/agent_config.rs:28-49](file://src-tauri/src/agents/agent_config.rs#L28-L49)
- [src-tauri/src/agents/agent_config.rs:217-259](file://src-tauri/src/agents/agent_config.rs#L217-L259)
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)

**章节来源**
- [src-tauri/src/agents/agent_config.rs:28-49](file://src-tauri/src/agents/agent_config.rs#L28-L49)
- [src-tauri/src/agents/agent_config.rs:217-259](file://src-tauri/src/agents/agent_config.rs#L217-L259)
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)

### 模型目录管理
- 静态目录：models_for_adapter 为各适配器提供固定模型列表。
- Cursor 动态目录：
  - 通过 cursor-agent --list-models 拉取，解析文本行提取模型 ID
  - 全局缓存 CursorCache（models/synced_at/source/refreshing）
  - 后台任务 start_cursor_model_sync_loop 首次刷新 + 周期刷新（OHMYWORKPANEL_CURSOR_MODEL_SYNC_SECS）
  - catalog_response 合并静态目录与 Cursor 动态目录

```mermaid
flowchart TD
CStart(["catalog_response"]) --> Static["静态模型(models_for_adapter)"]
CStart --> CursorSync["读取 CursorCache"]
CursorSync --> NeedRefresh{"需要刷新?"}
NeedRefresh --> |是| Refresh["spawn(cursor-agent --list-models)"]
Refresh --> ParseModels["解析模型ID列表"]
ParseModels --> UpdateCache["更新缓存(source=live)"]
NeedRefresh --> |否| UseCache["使用缓存(source=fallback/live)"]
UpdateCache --> Merge["合并 adapters 映射"]
UseCache --> Merge
Merge --> Return["返回 AgentModelsResponse"]
```

**图示来源**
- [src-tauri/src/agents/adapters/models.rs:1-44](file://src-tauri/src/agents/adapters/models.rs#L1-L44)
- [src-tauri/src/agents/model_catalog.rs:68-102](file://src-tauri/src/agents/model_catalog.rs#L68-L102)
- [src-tauri/src/agents/model_catalog.rs:110-155](file://src-tauri/src/agents/model_catalog.rs#L110-L155)
- [src-tauri/src/agents/model_catalog.rs:157-184](file://src-tauri/src/agents/model_catalog.rs#L157-L184)
- [src-tauri/src/agents/model_catalog.rs:201-239](file://src-tauri/src/agents/model_catalog.rs#L201-L239)
- [src-tauri/src/agents/model_catalog.rs:241-267](file://src-tauri/src/agents/model_catalog.rs#L241-L267)

**章节来源**
- [src-tauri/src/agents/adapters/models.rs:1-44](file://src-tauri/src/agents/adapters/models.rs#L1-L44)
- [src-tauri/src/agents/model_catalog.rs:68-102](file://src-tauri/src/agents/model_catalog.rs#L68-L102)
- [src-tauri/src/agents/model_catalog.rs:110-155](file://src-tauri/src/agents/model_catalog.rs#L110-L155)
- [src-tauri/src/agents/model_catalog.rs:157-184](file://src-tauri/src/agents/model_catalog.rs#L157-L184)
- [src-tauri/src/agents/model_catalog.rs:201-267](file://src-tauri/src/agents/model_catalog.rs#L201-L267)

### 任务执行流程与结果回调
run_streaming 负责：
- 工作目录校验（禁止 "/"）
- 根据 SpawnSpec 构建参数并设置工作目录、stdin/stdout/stderr
- 特殊处理：
  - Codex：未启用 native_auth 时注入 OPENAI_API_KEY（成员 key > 环境变量 > ~/.codex/auth.json）
  - OpenClaw：stdout 可能为空，stderr 含 JSON payloads，需回退解析
- 流式事件：逐行解析，channel 区分 thinking/artifact/final 等，支持 Append/Replace 模式
- 超时与取消：token 原子标志位 + 超时 kill 子进程
- 结果聚合：捕获 session_id，失败时格式化错误信息（过滤噪声、优先显示 hint）

```mermaid
flowchart TD
EStart(["run_streaming"]) --> ValidateWS["校验工作目录"]
ValidateWS --> BuildCmd["prepare_command + args(build_args)"]
BuildCmd --> EnvKey{"Codex 非 native_auth?"}
EnvKey --> |是| InjectKey["注入 OPENAI_API_KEY"]
EnvKey --> |否| Spawn["spawn 子进程"]
InjectKey --> Spawn
Spawn --> ReadStdout["BufReader.lines()"]
Spawn --> ReadStderr["异步收集 stderr"]
ReadStdout --> ParseEvt["parse_event(line)"]
ParseEvt --> Emit["on_delta(channel, text, replace)"]
ReadStdout --> Timeout{"超时/取消?"}
Timeout --> |是| Kill["kill 子进程"]
Timeout --> |否| Loop["继续循环"]
Emit --> Loop
Loop --> Done["wait 子进程 + 汇总 stderr"]
Done --> Finalize{"OpenClaw 回退? 状态码成功?"}
Finalize --> Ok["返回 session_id"]
Finalize --> Err["format_cli_failure 返回错误"]
```

**图示来源**
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/adapters/mod.rs:538-562](file://src-tauri/src/agents/adapters/mod.rs#L538-L562)

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/adapters/mod.rs:538-562](file://src-tauri/src/agents/adapters/mod.rs#L538-L562)

### 错误处理与重试策略
- CLI 失败格式化：过滤无关日志（如 stdin 提示、thread main 堆栈），优先展示结构化 hint（例如 Codex 的 error/turn.failed message）。
- OpenClaw stderr 恢复：当 stdout 为空且未收到 final，尝试从 stderr 解析 payloads[].text。
- 取消与超时：AtomicBool 控制取消；超时后 kill 子进程并返回错误。
- Chatbot 非流式调用：通过 curl 调用 OpenAI 兼容 API，自动补全 /v1/chat/completions，HTML 响应识别与错误提示。

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:524-562](file://src-tauri/src/agents/adapters/mod.rs#L524-L562)
- [src-tauri/src/agents/adapters/mod.rs:440-474](file://src-tauri/src/agents/adapters/mod.rs#L440-L474)
- [src-tauri/src/agents/adapters/chatbot.rs:143-232](file://src-tauri/src/agents/adapters/chatbot.rs#L143-L232)

## 依赖关系分析
- 适配器与运行器：所有内置适配器通过 AdapterKind.build_args 与 parse_event 接入统一运行器。
- 清单与内置：SpawnSpec 统一封装，resolve_adapter 优先匹配清单，否则回退到内置。
- 配置与适配器：agent_config 在导入时写入 home 配置并同步成员，影响运行时可执行文件与模型选择。
- 模型目录：model_catalog 依赖 adapters/models 静态目录，并对 Cursor 做动态同步。

```mermaid
graph LR
Manifest["manifest.rs"] --> Spec["SpawnSpec"]
Builtins["adapters/*.rs"] --> Spec
Spec --> Runner["adapters/mod.rs run_streaming"]
Config["agent_config.rs"] --> DB["数据库/成员配置"]
Catalog["model_catalog.rs"] --> StaticModels["adapters/models.rs"]
Catalog --> CursorBin["cursor-agent"]
```

**图示来源**
- [src-tauri/src/agents/adapters/manifest.rs:268-295](file://src-tauri/src/agents/adapters/manifest.rs#L268-L295)
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)
- [src-tauri/src/agents/model_catalog.rs:201-267](file://src-tauri/src/agents/model_catalog.rs#L201-L267)

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:268-295](file://src-tauri/src/agents/adapters/manifest.rs#L268-L295)
- [src-tauri/src/agents/adapters/mod.rs:282-474](file://src-tauri/src/agents/adapters/mod.rs#L282-L474)
- [src-tauri/src/agents/agent_config.rs:382-544](file://src-tauri/src/agents/agent_config.rs#L382-L544)
- [src-tauri/src/agents/model_catalog.rs:201-267](file://src-tauri/src/agents/model_catalog.rs#L201-L267)

## 性能与可靠性
- 进程 IO 与事件解析
  - 使用 BufReader.lines 逐行读取 stdout，避免一次性加载大输出。
  - stderr 异步收集，减少阻塞。
  - OpenClaw 多行 JSON 缓冲直到完整解析，避免将中间片段误发至聊天。
- 超时与取消
  - 每 200ms 检查取消标志与超时阈值，及时 kill 子进程，防止资源泄漏。
- 模型目录缓存
  - Cursor 模型列表使用 OnceLock + Mutex 的全局缓存，避免频繁 spawn 子进程。
  - 后台定时刷新，可通过环境变量关闭或调整间隔。
- 可执行文件查找
  - PATH 扫描 + Windows npm 全局路径探测，提高可移植性。
  - Windows 脚本包装（cmd.exe/powershell.exe）提升兼容性。

[本节为通用性能讨论，不直接分析具体文件]

## 故障排查指南
- 无法找到可执行文件
  - 检查 PATH 是否包含目标 CLI；Windows 下检查 APPDATA/npm 全局路径。
  - 确认适配器候选名是否正确（如 cursor 优先 agent，其次 cursor-agent）。
- Codex 认证失败
  - 确认已配置 OPENAI_API_KEY（成员 key > OHMYWORKPANEL_CODEX_API_KEY/OPENAI_API_KEY > ~/.codex/auth.json）。
  - 若启用 native_auth，确保 CLI 已登录对应 provider。
- OpenClaw 无输出
  - 检查 stderr 是否包含 payloads JSON；程序会尝试回退解析。
  - 确认 gateway/embedded 切换正常。
- 超时或异常退出
  - 查看 format_cli_failure 输出的清理后 stderr，关注结构化 hint。
  - 适当增加 timeout_secs（清单中可配置）。
- Chatbot API 返回 HTML
  - 确认 api_url 指向 OpenAI 兼容端点（自动拼接 /chat/completions 或 /v1/chat/completions）。

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:185-236](file://src-tauri/src/agents/adapters/mod.rs#L185-L236)
- [src-tauri/src/agents/adapters/mod.rs:538-562](file://src-tauri/src/agents/adapters/mod.rs#L538-L562)
- [src-tauri/src/agents/adapters/codex.rs:21-81](file://src-tauri/src/agents/adapters/codex.rs#L21-L81)
- [src-tauri/src/agents/adapters/chatbot.rs:143-232](file://src-tauri/src/agents/adapters/chatbot.rs#L143-L232)

## 结论
Agent 适配器系统通过统一的 SpawnSpec 与 AdapterKind 抽象，将多种外部 CLI 工具纳入一致的流式执行框架；清单式适配器进一步扩展了生态，使新增适配器无需修改核心代码即可接入。配置体系支持一键迁移与自动安装，模型目录兼顾静态与动态同步，整体具备良好的可扩展性与可维护性。

[本节为总结性内容，不直接分析具体文件]

## 附录：自定义适配器开发指南

### 适配器模板（*.adapter.json）
- 必填字段：id、executables、args（必须包含独立的 {prompt}）
- 可选字段：display_name、stream、resume_flag、model_flag、timeout_secs
- 安全约束：
  - id 仅允许小写字母、数字与连字符，且不能以连字符开头
  - executables 不能是 shell（sh/bash/zsh/cmd/powershell/-c 等）
  - args 中的占位符必须单独作为 argv 元素，不允许插值拼接

示例结构（示意）：
- id: "acme-cli"
- display_name: "Acme CLI"
- executables: ["acme", "acme-cli"]
- args: ["run", "{prompt}", "--json"]
- stream: "jsonl"
- resume_flag: "--resume"
- model_flag: "--model"
- timeout_secs: 120

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:98-129](file://src-tauri/src/agents/adapters/manifest.rs#L98-L129)
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)

### 清单注册与发现
- 放置清单文件到 OHMYWORKPANEL_ADAPTER_ROOTS 或 OHMYWORKPANEL_ROOT/adapters 目录下
- 程序启动时会扫描并缓存清单，随后 resolve_adapter 可匹配到该适配器
- catalog 会合并内置与清单适配器，source 标记为 "manifest"

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:201-248](file://src-tauri/src/agents/adapters/manifest.rs#L201-L248)
- [src-tauri/src/agents/adapters/manifest.rs:297-320](file://src-tauri/src/agents/adapters/manifest.rs#L297-L320)

### 参数展开与会话恢复
- {prompt}：替换为用户输入
- {model}：当存在 model_flag 或未显式传入时，自动追加 --model <model>
- {session}：当存在 resume_flag 时，自动追加 --resume <session>
- persists_session：清单中若声明 resume_flag，则视为支持会话恢复

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)
- [src-tauri/src/agents/adapters/manifest.rs:357-368](file://src-tauri/src/agents/adapters/manifest.rs#L357-L368)

### 事件解析与流式协议
- stream: "jsonl" | "plain" | "cursor-stream-json"
- plain：每行作为 final 文本追加
- jsonl/cursor-stream-json：使用 parse_agent_event 解析 channel/text/mode/session_id

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:389-402](file://src-tauri/src/agents/adapters/manifest.rs#L389-L402)

### 测试方法
- 单元测试覆盖：
  - 清单解析与校验（非法 id、shell argv、占位符拼接）
  - 参数展开（{prompt}/{model}/{session} 的行为）
  - 清单目录加载与 catalog 合并
- 冒烟测试：
  - 使用 mock 适配器验证 UI 流式事件渲染
  - 使用 chatbot 非流式调用验证 OpenAI 兼容 API 连通性

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:440-543](file://src-tauri/src/agents/adapters/manifest.rs#L440-L543)
- [src-tauri/src/agents/adapters/mock.rs:1-9](file://src-tauri/src/agents/adapters/mock.rs#L1-L9)
- [src-tauri/src/agents/adapters/chatbot.rs:143-232](file://src-tauri/src/agents/adapters/chatbot.rs#L143-L232)

### 与 Tauri 命令层的集成方式
- 命令层通过 agents 模块暴露的能力：
  - 适配器目录与清单：catalog、resolve_adapter
  - 配置导入导出：build_bundle、import、redact_bundle
  - 模型目录：catalog_response、start_cursor_model_sync_loop
- 前端通过 Tauri 命令调用这些能力，完成适配器选择、任务执行与结果回调。

[本节为概念性说明，不直接分析具体文件]