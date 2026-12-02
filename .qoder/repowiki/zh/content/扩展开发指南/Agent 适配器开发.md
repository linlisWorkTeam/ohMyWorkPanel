# Agent 适配器开发

<cite>
**本文引用的文件**   
- [src-tauri/src/agents/adapters/mod.rs](file://src-tauri/src/agents/adapters/mod.rs)
- [src-tauri/src/agents/adapters/manifest.rs](file://src-tauri/src/agents/adapters/manifest.rs)
- [src-tauri/src/agents/adapters/parse.rs](file://src-tauri/src/agents/adapters/parse.rs)
- [src-tauri/src/agents/adapters/models.rs](file://src-tauri/src/agents/adapters/models.rs)
- [src-tauri/src/agents/adapters/codex.rs](file://src-tauri/src/agents/adapters/codex.rs)
- [src-tauri/src/agents/adapters/claude.rs](file://src-tauri/src/agents/adapters/claude.rs)
- [src-tauri/src/agents/adapters/cursor.rs](file://src-tauri/src/agents/adapters/cursor.rs)
- [src-tauri/src/agents/adapters/opencode.rs](file://src-tauri/src/agents/adapters/opencode.rs)
- [src-tauri/src/agents/adapters/dsh.rs](file://src-tauri/src/agents/adapters/dsh.rs)
- [src-tauri/src/agents/adapters/mock.rs](file://src-tauri/src/agents/adapters/mock.rs)
- [src/agents/adaptersCatalog.ts](file://src/agents/adaptersCatalog.ts)
- [docs/reference/cli.md](file://docs/reference/cli.md)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与稳定性](#性能与稳定性)
8. [调试与测试指南](#调试与测试指南)
9. [结论](#结论)
10. [附录：适配器实现清单](#附录适配器实现清单)

## 引言
本指南面向需要在 LinlisWorkPanel 中集成新的 AI CLI 工具的开发者。仓库采用“Rust 后端适配器 + TypeScript 前端目录”的双层设计：Rust 负责进程启动、参数拼装、流式输出解析、错误处理；TypeScript 提供适配器目录、模型目录和配置构建逻辑。通过标准接口、消息协议和声明式清单，新增适配器可以最小侵入地接入现有调度与 UI。

## 项目结构
Agent 适配器的关键代码集中在 Rust 的 `src-tauri/src/agents/adapters` 目录，以及前端的 `src/agents/adaptersCatalog.ts`。

```mermaid
graph TB
subgraph "前端"
AC["adaptersCatalog.ts<br/>适配器选项与载荷"]
end
subgraph "后端Rust"
MOD["adapters/mod.rs<br/>统一入口/进程运行"]
MAN["adapters/manifest.rs<br/>声明式清单扫描/展开"]
PAR["adapters/parse.rs<br/>事件解析/通道分类"]
MDS["adapters/models.rs<br/>模型目录"]
COD["adapters/codex.rs"]
CLD["adapters/claude.rs"]
CRS["adapters/cursor.rs"]
OPC["adapters/opencode.rs"]
DSH["adapters/dsh.rs"]
MK["adapters/mock.rs"]
end
AC --> MOD
MOD --> MAN
MOD --> PAR
MOD --> MDS
MOD --> COD
MOD --> CLD
MOD --> CRS
MOD --> OPC
MOD --> DSH
MOD --> MK
```

**图表来源**
- [src/agents/adaptersCatalog.ts:1-58](file://src/agents/adaptersCatalog.ts#L1-L58)
- [src-tauri/src/agents/adapters/mod.rs:1-179](file://src-tauri/src/agents/adapters/mod.rs#L1-L179)
- [src-tauri/src/agents/adapters/manifest.rs:1-543](file://src-tauri/src/agents/adapters/manifest.rs#L1-L543)
- [src-tauri/src/agents/adapters/parse.rs:1-655](file://src-tauri/src/agents/adapters/parse.rs#L1-L655)
- [src-tauri/src/agents/adapters/models.rs:1-72](file://src-tauri/src/agents/adapters/models.rs#L1-L72)

**章节来源**
- [src/agents/adaptersCatalog.ts:1-58](file://src/agents/adaptersCatalog.ts#L1-L58)
- [src-tauri/src/agents/adapters/mod.rs:1-179](file://src-tauri/src/agents/adapters/mod.rs#L1-L179)

## 核心组件
- 适配器枚举与统一入口：定义内置适配器种类、候选可执行文件、参数构建、事件解析。
- 声明式清单：支持外部 `*.adapter.json` 描述新 CLI 的可执行文件、参数模板、流式方言、超时等。
- 事件解析器：将不同 CLI 的 JSONL/纯文本输出统一为带 channel、text、session_id、mode 的标准事件。
- 模型目录：按适配器返回可选模型列表，供前端下拉选择。
- 具体适配器实现：Codex、Claude、Cursor、OpenCode、DeepSeek Harness、Mock 等各自封装命令参数。

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/manifest.rs:16-56](file://src-tauri/src/agents/adapters/manifest.rs#L16-L56)
- [src-tauri/src/agents/adapters/parse.rs:3-15](file://src-tauri/src/agents/adapters/parse.rs#L3-L15)
- [src-tauri/src/agents/adapters/models.rs:1-44](file://src-tauri/src/agents/adapters/models.rs#L1-L44)

## 架构总览
下图展示从前端选择适配器到后端启动 CLI、解析流式输出并回传 UI 的完整流程。

```mermaid
sequenceDiagram
participant FE as "前端<br/>adaptersCatalog.ts"
participant BE as "后端入口<br/>adapters/mod.rs"
participant MS as "清单解析<br/>adapters/manifest.rs"
participant AD as "具体适配器<br/>codex/claude/cursor/..."
participant PR as "事件解析<br/>adapters/parse.rs"
participant CLI as "外部 CLI 进程"
FE->>BE : 选择适配器/模型/会话
BE->>MS : resolve_adapter() / candidates()
MS-->>BE : SpawnSpec(Builtin|Manifest)
BE->>AD : build_args(prompt, session_id, model)
BE->>CLI : spawn(工作目录+参数+stdin=null)
CLI-->>BE : stdout/stderr 流
BE->>PR : parse_agent_event(line)
PR-->>BE : ParsedEvent(channel,text,session_id,mode)
BE-->>FE : on_delta(channel,text,replace)
```

**图表来源**
- [src/agents/adaptersCatalog.ts:20-58](file://src/agents/adaptersCatalog.ts#L20-L58)
- [src-tauri/src/agents/adapters/mod.rs:158-179](file://src-tauri/src/agents/adapters/mod.rs#L158-L179)
- [src-tauri/src/agents/adapters/manifest.rs:268-409](file://src-tauri/src/agents/adapters/manifest.rs#L268-L409)
- [src-tauri/src/agents/adapters/parse.rs:22-224](file://src-tauri/src/agents/adapters/parse.rs#L22-L224)

## 详细组件分析

### 标准接口与统一入口
- 适配器种类枚举：集中维护 mock、codex、claude-code、opencode、openclaw、cursor、dsh 等内置类型。
- 可执行文件发现：优先使用用户配置的绝对路径；否则在 PATH 中查找候选名；Windows 额外兼容 npm shim。
- 参数构建：每种适配器实现 `build_args`，统一由入口分发。
- 事件解析：统一调用 `parse_agent_event`，将不同 CLI 的输出映射为标准事件。

```mermaid
classDiagram
class AdapterKind {
+parse(s)
+as_str()
+candidate_executables()
+resolve_executable(configured)
+build_args(prompt, session_id, model)
+parse_event(line)
}
class SpawnSpec {
+id()
+builtin_kind()
+persists_session()
+timeout_secs(fallback)
+build_args(prompt, session_id, model)
+parse_event(line)
+resolve_executable(configured)
}
class Manifest {
+id
+display_name
+executables
+args
+stream
+resume_flag
+model_flag
+timeout_secs
}
AdapterKind <.. SpawnSpec : "Builtin"
Manifest <.. SpawnSpec : "Manifest"
```

**图表来源**
- [src-tauri/src/agents/adapters/mod.rs:34-179](file://src-tauri/src/agents/adapters/mod.rs#L34-L179)
- [src-tauri/src/agents/adapters/manifest.rs:16-56](file://src-tauri/src/agents/adapters/manifest.rs#L16-L56)
- [src-tauri/src/agents/adapters/manifest.rs:342-409](file://src-tauri/src/agents/adapters/manifest.rs#L342-L409)

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:110-179](file://src-tauri/src/agents/adapters/mod.rs#L110-L179)
- [src-tauri/src/agents/adapters/manifest.rs:268-409](file://src-tauri/src/agents/adapters/manifest.rs#L268-L409)

### 消息协议与状态管理
- 标准事件结构：包含 channel（thinking/artifact/final）、text、session_id、mode（Append/Replace）。
- 通道分类：根据 type/role/kind/subtype/name/event 等字段推断 thinking、artifact 或 final。
- 会话 ID：从多种常见字段提取，用于 resume 或关联上下文。
- 最终结果：对 OpenClaw/Codex/Cursor 等不同格式做兜底，避免把信封 JSON 泄露到聊天气泡。

```mermaid
flowchart TD
Start(["输入一行输出"]) --> TryJSON["尝试解析为 JSON"]
TryJSON --> |失败| Plain["作为纯文本<br/>channel=final"]
TryJSON --> |成功| Classify["识别 type/subtype/role 等线索"]
Classify --> OpenClaw{"是否 OpenClaw 信封?"}
OpenClaw --> |是| OC["提取 payloads[].text<br/>session_id 来自 meta"]
OpenClaw --> |否| Codex{"是否 Codex JSONL?"}
Codex --> |是| CD["thread/turn/item 生命周期<br/>tool/command/file_change -> artifact"]
Codex --> |否| Cursor{"是否 Cursor stream-json?"}
Cursor --> |是| CR["assistant 内容拼接<br/>timestamp_ms/partial -> Append"]
Cursor --> |否| Generic["通用分类: thinking/tool/result"]
OC --> Out(["输出 ParsedEvent"])
CD --> Out
CR --> Out
Generic --> Out
Plain --> Out
```

**图表来源**
- [src-tauri/src/agents/adapters/parse.rs:22-224](file://src-tauri/src/agents/adapters/parse.rs#L22-L224)
- [src-tauri/src/agents/adapters/parse.rs:235-360](file://src-tauri/src/agents/adapters/parse.rs#L235-L360)

**章节来源**
- [src-tauri/src/agents/adapters/parse.rs:3-15](file://src-tauri/src/agents/adapters/parse.rs#L3-L15)
- [src-tauri/src/agents/adapters/parse.rs:386-426](file://src-tauri/src/agents/adapters/parse.rs#L386-L426)
- [src-tauri/src/agents/adapters/parse.rs:468-510](file://src-tauri/src/agents/adapters/parse.rs#L468-L510)

### 适配器实现步骤
1. **CLI 命令封装**
   - 新建适配器模块，实现 `build_args(prompt, session_id?, model?)`。
   - 若需要候选可执行文件名，暴露 `candidate_executables()`。
   - 示例参考：[Claude](file://src-tauri/src/agents/adapters/claude.rs)、[Cursor](file://src-tauri/src/agents/adapters/cursor.rs)、[OpenCode](file://src-tauri/src/agents/adapters/opencode.rs)、[DeepSeek Harness](file://src-tauri/src/agents/adapters/dsh.rs)。

2. **参数映射**
   - 将前端传入的 prompt、session_id、model 映射为 CLI 参数。
   - 注意某些 CLI 忽略 session/model（如 dsh），需显式忽略。
   - 示例参考：[Codex 模型映射与环境变量注入](file://src-tauri/src/agents/adapters/codex.rs)、[Cursor 的 --resume/--model](file://src-tauri/src/agents/adapters/cursor.rs)。

3. **结果解析**
   - 如果 CLI 输出不是标准 JSONL，可在 `parse_agent_event` 中增加分支，或在 manifest 中使用 plain/jsonl/stream-json 方言。
   - 确保最终 text 不包含原始信封 JSON。
   - 示例参考：[OpenClaw 信封与混合 stderr 恢复](file://src-tauri/src/agents/adapters/parse.rs)、[OpenClaw 专用分支](file://src-tauri/src/agents/adapters/mod.rs)。

4. **错误处理**
   - 捕获 CLI 异常退出，清理噪音日志，优先显示结构化错误提示。
   - 对 Codex 的 401/turn.failed 等错误进行友好提示。
   - 示例参考：[CLI 失败格式化](file://src-tauri/src/agents/adapters/mod.rs)、[Codex 错误提示提取](file://src-tauri/src/agents/adapters/mod.rs)。

**章节来源**
- [src-tauri/src/agents/adapters/claude.rs:1-18](file://src-tauri/src/agents/adapters/claude.rs#L1-L18)
- [src-tauri/src/agents/adapters/cursor.rs:1-27](file://src-tauri/src/agents/adapters/cursor.rs#L1-L27)
- [src-tauri/src/agents/adapters/opencode.rs:1-17](file://src-tauri/src/agents/adapters/opencode.rs#L1-L17)
- [src-tauri/src/agents/adapters/dsh.rs:1-41](file://src-tauri/src/agents/adapters/dsh.rs#L1-L41)
- [src-tauri/src/agents/adapters/codex.rs:83-132](file://src-tauri/src/agents/adapters/codex.rs#L83-L132)
- [src-tauri/src/agents/adapters/mod.rs:538-562](file://src-tauri/src/agents/adapters/mod.rs#L538-L562)

### 模型目录集成
- 每个适配器可返回一组可选模型；空列表表示使用提供者默认。
- 前端通过 `models_for_adapter` 渲染下拉菜单。
- 部分适配器（如 dsh）由 profile 决定模型，不暴露给前端。

```mermaid
flowchart TD
A["选择适配器"] --> B["查询 models_for_adapter(adapter)"]
B --> C{"是否有模型列表?"}
C --> |是| D["前端渲染模型下拉"]
C --> |否| E["使用提供者默认模型"]
D --> F["构建参数时携带 model"]
E --> F
```

**图表来源**
- [src-tauri/src/agents/adapters/models.rs:3-44](file://src-tauri/src/agents/adapters/models.rs#L3-L44)

**章节来源**
- [src-tauri/src/agents/adapters/models.rs:1-72](file://src-tauri/src/agents/adapters/models.rs#L1-L72)

### 声明式清单与模型目录扩展
- 清单字段：id、display_name、executables、args、stream、resume_flag、model_flag、timeout_secs。
- 安全校验：拒绝 shell 可执行文件和危险 argv；要求 `{prompt}` 单独占一个元素；禁止占位符嵌入字符串。
- 扫描机制：支持环境变量指定根目录，自动加载 `*.adapter.json`。
- 与内置适配器合并：清单可覆盖内置显示名，也可新增自定义适配器。

```mermaid
flowchart TD
S["扫描 OHMYWORKPANEL_ADAPTER_ROOTS / ROOT/adapters"] --> L["加载 *.adapter.json"]
L --> V["validate_manifest: id/executables/args/stream 校验"]
V --> T["注册到内存表"]
T --> R["resolve_adapter(name) -> SpawnSpec"]
R --> E["expand_args: 替换 {prompt}/{model}/{session}"]
```

**图表来源**
- [src-tauri/src/agents/adapters/manifest.rs:98-129](file://src-tauri/src/agents/adapters/manifest.rs#L98-L129)
- [src-tauri/src/agents/adapters/manifest.rs:201-249](file://src-tauri/src/agents/adapters/manifest.rs#L201-L249)
- [src-tauri/src/agents/adapters/manifest.rs:268-321](file://src-tauri/src/agents/adapters/manifest.rs#L268-L321)
- [src-tauri/src/agents/adapters/manifest.rs:141-199](file://src-tauri/src/agents/adapters/manifest.rs#L141-L199)

**章节来源**
- [src-tauri/src/agents/adapters/manifest.rs:16-56](file://src-tauri/src/agents/adapters/manifest.rs#L16-L56)
- [src-tauri/src/agents/adapters/manifest.rs:98-129](file://src-tauri/src/agents/adapters/manifest.rs#L98-L129)
- [src-tauri/src/agents/adapters/manifest.rs:201-249](file://src-tauri/src/agents/adapters/manifest.rs#L201-L249)
- [src-tauri/src/agents/adapters/manifest.rs:268-321](file://src-tauri/src/agents/adapters/manifest.rs#L268-L321)
- [src-tauri/src/agents/adapters/manifest.rs:342-409](file://src-tauri/src/agents/adapters/manifest.rs#L342-L409)

### 前端适配器目录与载荷构建
- 前端维护内置适配器选项，并在远端不可用时回退。
- 远程提供者（Connecter）与普通 CLI 配置分离，避免凭据混用。
- 载荷构建：根据适配器类型生成不同字段集。

```mermaid
flowchart TD
U["用户选择适配器"] --> M["mergeCliAdapters(remote)"]
M --> P["buildAgentAdapterPayload(draft)"]
P --> |connecter-remote| C["adapter/connecterBaseUrl/connecterEnv/..."]
P --> |其他| N["adapter/executablePath/model"]
```

**图表来源**
- [src/agents/adaptersCatalog.ts:1-58](file://src/agents/adaptersCatalog.ts#L1-L58)

**章节来源**
- [src/agents/adaptersCatalog.ts:1-58](file://src/agents/adaptersCatalog.ts#L1-L58)

## 依赖关系分析
- 入口模块依赖清单解析、事件解析与各具体适配器。
- 清单模块依赖事件解析以统一输出方言。
- 各具体适配器仅关注自身 CLI 的参数构造，不直接处理流式解析。
- 前端与后端通过统一的适配器 id 和模型目录协作。

```mermaid
graph LR
MOD["adapters/mod.rs"] --> MAN["adapters/manifest.rs"]
MOD --> PAR["adapters/parse.rs"]
MOD --> COD["adapters/codex.rs"]
MOD --> CLD["adapters/claude.rs"]
MOD --> CRS["adapters/cursor.rs"]
MOD --> OPC["adapters/opencode.rs"]
MOD --> DSH["adapters/dsh.rs"]
MOD --> MK["adapters/mock.rs"]
AC["adaptersCatalog.ts"] --> MOD
```

**图表来源**
- [src-tauri/src/agents/adapters/mod.rs:1-12](file://src-tauri/src/agents/adapters/mod.rs#L1-L12)
- [src-tauri/src/agents/adapters/manifest.rs:4-8](file://src-tauri/src/agents/adapters/manifest.rs#L4-L8)
- [src/agents/adaptersCatalog.ts:1-18](file://src/agents/adaptersCatalog.ts#L1-L18)

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:1-12](file://src-tauri/src/agents/adapters/mod.rs#L1-L12)
- [src-tauri/src/agents/adapters/manifest.rs:4-8](file://src-tauri/src/agents/adapters/manifest.rs#L4-L8)

## 性能与稳定性
- 流式读取：使用异步 BufReader 逐行读取 stdout，stderr 独立任务收集诊断信息。
- 超时控制：基于 Instant 计时，达到 timeout 后 kill 子进程并返回错误。
- 取消机制：AtomicBool 令牌允许中断长任务。
- OpenClaw 特殊处理：缓冲多行 JSON，直到可解析再派发，避免半包污染 UI。
- 失败清理：过滤 stdin 噪音、线程栈信息等无关日志，提升可读性。

```mermaid
flowchart TD
S["spawn CLI"] --> R["并行读取 stdout/stderr"]
R --> Loop{"循环读取"}
Loop --> |有行| Parse["解析事件/写入 on_delta"]
Loop --> |无行| Exit["等待进程结束"]
Loop --> |定时检查| Check{"token 或 超时?"}
Check --> |是| Kill["kill 子进程"]
Check --> |否| Loop
Exit --> Status{"status.success?"}
Status --> |否| Err["format_cli_failure"]
Status --> |是| Done["返回 captured_session"]
```

**图表来源**
- [src-tauri/src/agents/adapters/mod.rs:288-474](file://src-tauri/src/agents/adapters/mod.rs#L288-L474)
- [src-tauri/src/agents/adapters/mod.rs:538-562](file://src-tauri/src/agents/adapters/mod.rs#L538-L562)

**章节来源**
- [src-tauri/src/agents/adapters/mod.rs:288-474](file://src-tauri/src/agents/adapters/mod.rs#L288-L474)

## 调试与测试指南
- 日志输出：stderr 被收集并在失败时折叠成用户可见的错误消息；OpenClaw 的 stderr 可能包含 JSON 信封，解析器会尝试恢复有效 payload。
- 模拟测试：mock 适配器提供固定流式事件，适合 UI 冒烟测试。
- 单元测试：
  - 适配器最终文本契约：验证各适配器 fixture 的最终 text 不含信封 JSON 或网关噪音。
  - 参数构建契约：断言各适配器的 build_args 符合 CLI 约定。
  - 清单校验：拒绝 shell 可执行、shell argv、非法 id、占位符嵌入等。
  - 事件解析：thinking/tool/result/assistant/OpenClaw/Codex 等场景断言。
- 本地运行与真实 Agent：先安装并登录对应 CLI，再在应用中选择适配器；Windows 上 cmd.exe 命令行长度限制需注意原生 exe 路径。

**章节来源**
- [src-tauri/src/agents/adapters/mock.rs:1-9](file://src-tauri/src/agents/adapters/mock.rs#L1-L9)
- [src-tauri/src/agents/adapters/mod.rs:564-800](file://src-tauri/src/agents/adapters/mod.rs#L564-L800)
- [src-tauri/src/agents/adapters/manifest.rs:440-543](file://src-tauri/src/agents/adapters/manifest.rs#L440-L543)
- [src-tauri/src/agents/adapters/parse.rs:512-655](file://src-tauri/src/agents/adapters/parse.rs#L512-L655)
- [docs/reference/cli.md:1-43](file://docs/reference/cli.md#L1-L43)

## 结论
LinlisWorkPanel 的 Agent 适配器体系通过统一入口、声明式清单和标准化事件协议，实现了多 CLI 的统一接入。新增适配器只需实现参数构建与候选可执行文件，即可复用现有的流式解析、错误处理、超时控制和前端目录。对于复杂输出格式，可通过清单方言或解析器扩展完成适配。

## 附录：适配器实现清单
- Claude：简单参数拼装，支持可选 model。
- Codex：强制 DeepSeek provider/base_url/env_key，支持 native auth 模式与 legacy model 映射。
- Cursor：支持 --resume 会话恢复、--model 模型选择、stream-json 输出。
- OpenCode：run 命令 + json 格式，可选 model。
- DeepSeek Harness：headless profile，忽略 session/model。
- Mock：固定流式事件，便于 UI 测试。
- 清单方式：适用于任意 CLI，仅需提供 executables、args、stream、resume_flag、model_flag、timeout_secs。

**章节来源**
- [src-tauri/src/agents/adapters/claude.rs:1-18](file://src-tauri/src/agents/adapters/claude.rs#L1-L18)
- [src-tauri/src/agents/adapters/codex.rs:1-132](file://src-tauri/src/agents/adapters/codex.rs#L1-L132)
- [src-tauri/src/agents/adapters/cursor.rs:1-27](file://src-tauri/src/agents/adapters/cursor.rs#L1-L27)
- [src-tauri/src/agents/adapters/opencode.rs:1-17](file://src-tauri/src/agents/adapters/opencode.rs#L1-L17)
- [src-tauri/src/agents/adapters/dsh.rs:1-41](file://src-tauri/src/agents/adapters/dsh.rs#L1-L41)
- [src-tauri/src/agents/adapters/mock.rs:1-9](file://src-tauri/src/agents/adapters/mock.rs#L1-L9)
- [src-tauri/src/agents/adapters/manifest.rs:16-56](file://src-tauri/src/agents/adapters/manifest.rs#L16-L56)