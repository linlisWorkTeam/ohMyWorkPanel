## 1. 使用的系统与框架

仓库没有引入第三方日志库（Cargo.toml 中无 `tracing`/`log`/`slog`，前端无 `winston`/`pino`/`bunyan`）。日志系统的核心是**自实现的、以 SQLite 为后端的结构化日志表**，通过 Tauri 命令 / Web API 暴露给 React 前端。

- Rust 后端：使用 `rusqlite` + `chrono` + `serde_json` 直接读写 SQLite 中的 `logs` 表；调试输出用 `println!` / `eprintln!`（如 `src-tauri/src/bin/dblog.rs`、`agents/model_catalog.rs`），这些不属于持久化日志通道。
- 前端：React 组件 `src/observability/LogsPanel.tsx` 通过 `api.listLogs` / `api.countLogs` / `api.clearLogs` 拉取并展示日志，按 `level` 和 `source` 过滤。

## 2. 关键文件与包

| 路径 | 职责 |
|---|---|
| `src/types.ts` (L453-L470) | 定义 `LogLevel = "debug" | "info" | "warn" | "error"`、`LogEntry`、`LogQueryFilter` 类型 |
| `src/api.ts` (L153-L161) | Tauri 模式下的日志 API：`list_logs` / `count_logs` / `clear_logs` 三个 Tauri invoke |
| `src/api-web.ts` (L412-L429) | Web 模式下的日志 API：REST `/api/logs` GET/DELETE |
| `src/api-tauri.ts` (L111-L118) | Tauri 模式的 Tauri invoke 封装 |
| `src/observability/LogsPanel.tsx` | 前端日志查看面板，支持分页、级别筛选、来源搜索、清空 |
| `src/observability/ObservabilityPage.tsx` | 可观测页入口，将 LogsPanel 作为「日志」tab |
| `src-tauri/Cargo.toml` | 依赖声明：`rusqlite`、`chrono`、`serde_json`（无 tracing/log） |
| `src-tauri/src/bin/dblog.rs` | 独立 CLI 工具，直接查询 SQLite `logs` 表做诊断输出 |

## 3. 架构与约定

### 数据结构
`LogEntry` 字段（`src/types.ts:455-462`）：
```ts
interface LogEntry {
  id: string;
  level: string;   // 实际取值受 LogLevel 约束
  source: string;  // 来源标识
  message: string;
  details: string | null;  // 可选的扩展详情
  createdAt: number;       // 毫秒时间戳
}
```
`LogQueryFilter`（L464-L470）支持 `limit` / `offset` / `level` / `source` / `since` 五种过滤维度。

### 写入端（Rust）
日志条目被持久化到 SQLite 的 `logs` 表中。`dblog.rs` 中对 `logs` 表的查询格式 `[ts] {lvl} {src}: {msg}` 表明该表至少包含 `ts`、`level`、`source`、`message` 等列。Tauri 命令层提供 `list_logs`、`count_logs`、`clear_logs` 三个命令（由 `api.ts` 调用）。

### 读取端（前端）
- `LogsPanel` 默认每次加载 `PAGE=50` 条，通过 `offset` 分页追加。
- 同时并发调用 `countLogs` 获取总数，用于显示「共 N 条，已加载 M 条」。
- 支持按 `level`（全部/debug/info/warn/error）和 `source` 文本过滤。
- 提供「清空」按钮，调用 `api.clearLogs()` 并二次确认。
- `details` 字段折叠展示，点击展开 `<pre>`。

### 双模式适配
- **桌面模式**（Tauri）：`src/api.ts` 通过 `invoke("list_logs" | "count_logs" | "clear_logs")` 调用 Rust 命令。
- **Web 模式**：`src/api-web.ts` 走 HTTP REST `/api/logs`，GET 带 query params，DELETE 清空。

### 运行时调试输出
业务代码中仍有少量裸 `console.log` / `console.error` / `console.debug` / `console.warn`（例如 `src/kernel/host.ts` 的 `[kernel] ...` 前缀、`src/api-web.ts` 的 WebSocket error），这些不走 SQLite，仅输出到浏览器控制台或 Node stdout/stderr。

## 4. 约定与约束

- **日志级别**：前端侧通过 TypeScript 联合类型 `LogLevel = "debug" | "info" | "warn" | "error"` 强制四级枚举（`src/types.ts:453`），UI 下拉框也严格对应这四个值。
- **结构化字段**：所有持久化日志必须携带 `level`、`source`、`message`、`createdAt` 四个必填字段，`details` 可选；这是 `LogEntry` 接口在前后端共享的契约。
- **分页上限**：`LogsPanel` 硬编码 `PAGE = 50`，前端一次最多拉 50 条，超出需「加载更多」。
- **清空幂等性**：清空操作需要用户二次确认（`confirm("确定清空所有日志？此操作不可恢复。")`）。
- **平台差异**：桌面端不提供 metrics 接口，ObservabilityPage 会显式显示「仅 Web」提示（见文件头注释 `//! 能力差异显式表达：桌面没有 metrics 接口，会显示「仅 Web」而不是假 0。`）。
- **Rust 侧未集成 tracing/log crate**：Cargo.toml 中无相关依赖，生产日志通过 SQLite 表持久化；开发/诊断输出使用 `println!` / `eprintln!`（如 `bin/dblog.rs`、`agents/model_catalog.rs`），不进入 `logs` 表。
- **CLI 诊断工具**：`src-tauri/src/bin/dblog.rs` 是一个独立的 `dblog` 二进制，直接读取 SQLite 数据库打印最近 logs/run_events/messages 等表内容，用于离线排障。

## 5. 总结

ohMyWorkPanel 的日志系统是一个**轻量级、自实现的结构化日志子系统**：Rust 后端把日志写入 SQLite，前端通过 Tauri 命令或 Web REST 接口拉取并在 Observability → 日志 面板中分页浏览、按级别和来源过滤。它没有引入通用日志框架，也没有统一的 log-level 开关——级别由前端 UI 控制，Rust 侧则通过裸 `println!`/`eprintln!` 输出调试信息。