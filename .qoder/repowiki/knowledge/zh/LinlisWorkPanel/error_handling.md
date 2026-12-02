## 1. 总体方案

ohMyWorkPanel 是一个 Tauri 2 + React 的双端应用，错误处理在 Rust 后端与 TypeScript 前端采用不同策略：

- **Rust 后端**：以 `src-tauri/src/db.rs` 中定义的 `type AppResult<T> = Result<T, String>` 为统一返回类型，Tauri `#[tauri::command]` 层通过 `.map_err(|e| e.to_string())?` 把领域错误转为字符串；领域层（goals、kernel、agents 等）使用具名 `enum XxxError` 表达业务语义，并实现 `Display` + `std::error::Error` + `From<XxxError> for String`。
- **TypeScript 前端**：没有全局异常类或中间件，而是通过依赖注入的 `reportError(reason: unknown)` 回调作为统一错误出口，由 `chatEventBridge.ts` 集中调用；平台不可用场景直接在适配器函数中 `throw new Error(...)`。

仓库中未发现 `anyhow`/`thiserror`、`panic!`/`recover`、HTTP 状态码枚举、gRPC status 等通用错误框架。错误传播主要依靠 `Result` + `map_err` + `?`。

## 2. 关键文件与包

- `src-tauri/src/db.rs`：定义 `AppResult<T> = Result<T, String>`，是命令层的统一错误类型。
- `src-tauri/src/goals/driver.rs`：`DriverError { NotActive, Runner(String), Goal(String) }`，封装驱动器的三类失败。
- `src-tauri/src/goals/mod.rs`：`GoalError { NotActive, NotAwaitingApproval, Terminal }`，封装目标状态机非法操作。
- `src-tauri/src/kernel/context.rs`：`ServiceRegistryError { Duplicate, NotFound, TypeMismatch, Missing(Vec<&'static str>), Disposed }`，服务注册表错误。
- `src-tauri/src/kernel/manifest.rs`：`ManifestError { Parse, EmptyField, DuplicateKey, ConflictingKey, UnknownEntry, Load }`，插件清单校验错误。
- `src-tauri/src/kernel/plugin.rs`：`PluginLoadError { DuplicateId, MissingDependency, Cycle, ProvidesNotRegistered, Install }`，插件装载阶段错误。
- `src-tauri/src/commands/*.rs`：所有 `#[tauri::command]` 函数返回 `AppResult<T>`，并通过 `.map_err(|e| e.to_string())?` 将底层错误上抛。
- `src/chat/chatEventBridge.ts`：前端事件桥，统一通过 `deps.reportError` 上报异步副作用的错误。
- `src/api-tauri.ts`：桌面模式下的 Web API 适配层，对不支持的功能直接 `throw new Error("...仅 Web 服务可用")`。

## 3. 架构与约定

### 3.1 Rust 领域错误枚举

每个领域模块定义自己的 `enum XxxError`，字段携带上下文信息（如 `Missing(Vec<&'static str>)`、`DuplicateId(&'static str)`），并遵循同一模板：

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XxxError { ... }
impl fmt::Display for XxxError { ... }
impl std::error::Error for XxxError {}
impl From<XxxError> for String { fn from(e: Self) -> Self { e.to_string() } }
```\n
该模式在 `DriverError`、`GoalError`、`ServiceRegistryError`、`ManifestError`、`PluginLoadError` 中完全一致，说明是仓库内约定而非偶然。

### 3.2 命令层统一转成 `String`

`AppResult<T>` 是 `Result<T, String>`，命令函数签名形如 `fn foo(...) -> AppResult<T>`。I/O 错误通过 `.map_err(|e| e.to_string())?` 转换，业务错误通过 `?` 直接上抛（因为实现了 `From<XxxError> for String`）。这使 Tauri 侧无需自定义序列化器即可把错误字符串传回前端。

### 3.3 插件装载 fail-closed

`load_plugins` 在任一安装失败时调用 `ctx.dispose()` 释放上下文，注释明确写“失败时上下文会被释放（fail-closed），调用方不应继续使用它”。这是仓库中唯一显式 recover/fail-closed 语义的地方。

### 3.4 前端无全局 try/catch 中间件

前端错误处理分散但可识别：

- `chatEventBridge.ts` 把所有异步副作用（`refresh`、`resync`）的 `.catch(deps.reportError)` 收敛到单一回调，避免未捕获 Promise rejection。
- `api-tauri.ts` 对桌面模式不支持的接口直接 `throw new Error("...仅 Web 服务可用")`，由调用方 `try/catch` 处理。
- `stubs/tauri-event.ts` 中对健康检查 fetch 使用 `.catch(() => undefined)` 静默忽略。

不存在全局 `window.onerror`、`unhandledrejection` 监听器或统一的 error boundary 组件。

## 4. 观察到的约定与约束

- **领域错误必须具名枚举**：所有业务错误以 `enum XxxError` 表达，不使用裸 `String` 或 `Box<dyn Error>` 跨模块边界（除命令层转 `String` 外）。
- **错误枚举必须实现 `Display` + `std::error::Error` + `From<XxxError> for String`**：五个领域错误枚举均遵循此模板，便于直接 `?` 上抛到 `AppResult<String>`。
- **命令函数返回 `AppResult<T>`**：所有 `#[tauri::command]` 函数统一使用该别名，不直接暴露具体错误类型给前端。
- **I/O 错误一律 `.map_err(|e| e.to_string())?`**：数据库、文件系统、进程启动等 I/O 路径通过该模式归一化为字符串。
- **前端异步副作用统一走 `reportError`**：`chatEventBridge.ts` 中所有 `.catch(deps.reportError)` 表明新增异步副作用应复用该回调，而不是自行 `console.error`。
- **平台能力缺失用 `throw new Error`**：`api-tauri.ts` 对桌面模式不支持的 Web-only 功能直接抛出带中文提示的 `Error`，由上层 UI 捕获。
- **未发现 panic/recover 模式**：代码中未见 `panic!` 或 `std::panic::catch_unwind`，错误通过 `Result` 正常传播。
- **未发现 anyhow/thiserror**：`Cargo.toml` 未引入这两个 crate，错误链靠手动 `map_err` 拼接。
- **未发现 HTTP 状态码枚举**：Web 端通过 `fetch` 原始响应，错误判断逻辑散落在各调用处，没有统一的 `HttpError` 类型。
- **测试中使用假 `reportError`**：`chatEventBridge.test.ts` 传入 `reportError: () => calls.push("error")`，验证错误出口是否被调用，体现契约式测试风格。