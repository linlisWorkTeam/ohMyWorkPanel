## 1. 使用的系统与工具

- **Tauri 2**：桌面端宿主，`src-tauri/tauri.conf.json` 声明应用元数据、窗口尺寸、CSP、打包目标（NSIS）等。
- **Vite**：前端构建与开发服务器；`vite.config.ts` 暴露 `envPrefix: ["VITE_", "TAURI_"]`，仅将带这两个前缀的环境变量注入前端。
- **pnpm workspace**：通过 `package.json` 的 scripts 驱动 dev/build/test，不引入 dotenv 等运行时库——配置来源是进程环境。
- **Rust (`std::env::var`)**：后端所有运行时配置均通过 `std::env::var` 直接读取，无集中式 config crate。
- **JSON manifest 文件**：适配器清单 `*.adapter.json` 与扩展清单 `extension.manifest.json` 作为可发现的外部配置源。
- **systemd service 文件**：`deploy/systemd/*.service` 为生产部署提供进程级配置入口（工作目录、EnvironmentFile 等）。

## 2. 关键文件

| 文件 | 作用 |
|---|---|
| `src-tauri/tauri.conf.json` | Tauri 应用元数据、窗口、安全 CSP、打包配置 |
| `vite.config.ts` | Vite 端口 1420、`envPrefix`、测试排除规则 |
| `docs/reference/configuration.md` | 官方“已确认的开发配置”参考表（Vite 地址、环境变量前缀、适配器根） |
| `src-tauri/src/agents/adapters/codex.rs` | Codex 上游 URL / API Key / native auth 解析 |
| `src-tauri/src/agents/adapters/manifest.rs` | `OHMYWORKPANEL_ADAPTER_ROOTS` 扫描 `*.adapter.json` |
| `src-tauri/src/extensions.rs` | `OHMYWORKPANEL_EXTENSION_ROOTS` / `OHMYWORKPANEL_PANELLIVE_ROOT` 扩展发现 |
| `src-tauri/src/codex_proxy.rs` | `OHMYWORKPANEL_CODEX_PROXY_PORT` / `LOG` / `SCRIPT` / `ROOT` 控制 sidecar |
| `scripts/codex-deepseek-proxy.cjs` | Node sidecar 自身也读 `process.env.CODEX_*` / `OPENAI_API_KEY` |
| `deploy/systemd/*.service` | systemd 层启动参数与环境 |

## 3. 架构与约定

### 3.1 三层配置来源（按优先级从高到低）

1. **显式传入值**（函数参数 / 成员记录字段）：例如 `resolve_api_key(explicit)` 中 explicit 优先。
2. **进程环境变量**：以 `OHMYWORKPANEL_*` 命名空间为主，部分兼容第三方变量（`OPENAI_API_KEY`、`CODEX_HOME`、`HOME`、`USERPROFILE`）。
3. **文件系统默认值**：如 `~/.codex/auth.json`、`/AI/WorkPanelLive`、`/AI/AIHotel`、`scripts/codex-deepseek-proxy.cjs` 相对路径回退。

### 3.2 环境变量命名规范

- 项目内配置统一使用 `OHMYWORKPANEL_` 前缀，例如：
  - `OHMYWORKPANEL_CODEX_BASE_URL` / `OHMYWORKPANEL_CODEX_API_KEY` / `OHMYWORKPANEL_CODEX_NATIVE_AUTH` / `OHMYWORKPANEL_CODEX_PROXY_PORT` / `OHMYWORKPANEL_CODEX_PROXY_LOG` / `OHMYWORKPANEL_CODEX_PROXY_SCRIPT`
  - `OHMYWORKPANEL_ADAPTER_ROOTS`（`:` / `;` 分隔的多根）
  - `OHMYWORKPANEL_EXTENSION_ROOTS`（`:` / `;` 分隔）
  - `OHMYWORKPANEL_PANELLIVE_ROOT` / `OHMYWORKPANEL_PANELLIVE_TOKEN` / `OHMYWORKPANEL_EXTENSION_TOKEN`
  - `OHMYWORKPANEL_CURSOR_MODEL_SYNC_SECS` / `OHMYWORKPANEL_ROOT`
- 第三方密钥保持原变量名（`OPENAI_API_KEY`、`CODEX_HOME`），由代码在 fallback 链中读取。
- 前端构建时只注入带 `VITE_` 或 `TAURI_` 前缀的变量（见 `vite.config.ts` 第 9 行）。

### 3.3 外部清单配置

- **适配器清单**：扫描 `OHMYWORKPANEL_ADAPTER_ROOTS` 及 `OHMYWORKPANEL_ROOT/adapters`，加载所有 `*.adapter.json`，合并到内存表（`MANIFESTS` RwLock），支持 `reload_manifests()` 热重载。
- **扩展清单**：扫描 `OHMYWORKPANEL_EXTENSION_ROOTS`，始终合并 `OHMYWORKPANEL_PANELLIVE_ROOT`（默认 `/AI/WorkPanelLive`），并自动检测 `/AI/AIHotel/extension.manifest.json`。
- 清单格式为 JSON（`serde_json::from_str`），包含 id、display_name、executables、timeout_secs、stream 等字段。

### 3.4 侧车（Sidecar）启动配置

`codex_proxy.rs` 根据 `OHMYWORKPANEL_CODEX_PROXY_SCRIPT` → `OHMYWORKPANEL_ROOT/scripts/...` → 可执行旁 `scripts/` → `/AI/ohMyWorkPanel/scripts/...` 的顺序定位 Node sidecar，并通过 `.env("OHMYWORKPANEL_CODEX_PROXY_PORT", ...)` 向子进程传递端口。若端口已监听则复用已有进程，否则 spawn 新进程并在最多 2 秒内轮询端口就绪。

### 3.5 持久化配置

- 桌面模式使用 Tauri 应用数据目录中的 SQLite 数据库（`src-tauri/src/db.rs`）。
- Web 部署的数据目录由部署环境决定，文档明确禁止混用测试/生产数据目录。
- 扩展启用状态通过 `group_extensions` 表持久化（enabled flag + updated_at）。

## 4. 约定与约束

- **环境变量前缀**：前端构建只暴露 `VITE_`、`TAURI_` 前缀的变量（`vite.config.ts` 第 9 行强制）。这是构建期约束，不是运行时约定。
- **敏感信息不得入库**：`docs/reference/configuration.md` 明确写有“不要把 API Key、JWT、CLI 登录态或 SQLite 数据库提交到 Git”，且生产环境配置应通过部署环境提供，不要写入前端源码或公开文档示例。
- **适配器/扩展根分隔符**：`OHMYWORKPANEL_ADAPTER_ROOTS` 与 `OHMYWORKPANEL_EXTENSION_ROOTS` 均以 `:` 或 `;` 分割（`manifest.rs` 第 224 行、`extensions.rs` 第 100 行均 split([':', ';'])）。
- **Codex API Key 解析顺序**：显式传入 → `OHMYWORKPANEL_CODEX_API_KEY` → `OPENAI_API_KEY` → `~/.codex/auth.json`（`codex.rs` 注释与 `resolve_api_key_with` 实现共同定义该顺序）。
- **native_auth 开关取值**：`OHMYWORKPANEL_CODEX_NATIVE_AUTH` 取值为 `1` / `true` / `yes` / `on`（不区分大小写）即开启原生登录（`codex.rs` 第 72-80 行）。
- **模型同步关闭方式**：设置 `OHMYWORKPANEL_CURSOR_MODEL_SYNC_SECS=0` 禁用周期性模型刷新（`model_catalog.rs` 第 251 行日志断言）。
- **配置文件不可提交**：`.gitignore` 配合文档要求，`.env`、SQLite 数据库、API Key 不应进入版本库。
- **服务部署**：systemd service 文件位于 `deploy/systemd/`，用于 ohmyworkpanel 主进程、canary、proxy、watchdog、codex-proxy 等组件的守护与计时器管理。

## 5. 总结

该项目没有统一的配置框架（如 `config` crate 或 `.env` 文件加载器），而是采用**环境变量为主、JSON manifest 为辅、文件系统默认值兜底**的分层策略。运行时配置集中在各模块内部通过 `std::env::var` 读取，前端构建配置集中在 `vite.config.ts` 与 `tauri.conf.json`，并通过 `docs/reference/configuration.md` 维护一份“已确认的开发配置”参考表。这种设计简单直接，但新增配置项时需要同时在 Rust 模块、文档和 systemd 脚本中保持一致。