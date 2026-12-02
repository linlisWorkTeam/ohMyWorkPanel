# Tauri 服务架构

<cite>
**本文引用的文件**   
- [src-tauri/Cargo.toml](file://src-tauri/Cargo.toml)
- [src-tauri/tauri.conf.json](file://src-tauri/tauri.conf.json)
- [src-tauri/src/main.rs](file://src-tauri/src/main.rs)
- [src-tauri/src/lib.rs](file://src-tauri/src/lib.rs)
- [src-tauri/src/main_server.rs](file://src-tauri/src/main_server.rs)
- [src-tauri/src/web.rs](file://src-tauri/src/web.rs)
- [vite.config.ts](file://vite.config.ts)
- [vite.config.web.ts](file://vite.config.web.ts)
- [package.json](file://package.json)
- [src/api.ts](file://src/api.ts)
- [src/api-tauri.ts](file://src/api-tauri.ts)
- [src/api-web.ts](file://src/api-web.ts)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖与特性开关分析](#依赖与特性开关分析)
7. [性能与可观测性](#性能与可观测性)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：配置选项说明](#附录配置选项说明)

## 引言
本文面向“基于 Tauri 2.8 的 ohMyWorkPanel”桌面应用，系统性梳理其服务启动流程、GUI 模式与无头 Web 模式的切换机制、Rust 后端初始化路径、特性开关与依赖管理、桌面与 Web 模式的差异处理，以及平台兼容性设计。文档同时给出服务启动流程图和关键配置项说明，帮助读者从高层到代码层完整理解系统。

## 项目结构
仓库采用“前端 React + Vite + Tauri 2.8 + Rust 后端”的双端架构：
- 前端位于 src，提供统一 API 抽象层（api.ts），在桌面模式下通过 @tauri-apps/api/core.invoke 调用 Rust 命令；在 Web 模式下通过 fetch/WebSocket 访问后端 REST/WS。
- Rust 后端位于 src-tauri，包含两个二进制入口：
  - ohmyworkpanel：Tauri GUI 模式，默认启用 gui 特性。
  - ohmyworkpanel-server：纯 Web 服务模式，不依赖 Tauri GUI。
- Vite 提供两套构建配置：
  - vite.config.ts：开发服务器端口 1420，供 Tauri devUrl 使用。
  - vite.config.web.ts：Web 构建，将 @tauri-apps/* 模块替换为本地 stub，并将 ./api 别名指向 api-web.ts。

```mermaid
graph TB
subgraph "前端"
UI["React 应用<br/>src/App.tsx"]
ApiTs["API 抽象层<br/>src/api.ts"]
ApiTauri["Tauri 实现<br/>src/api-tauri.ts"]
ApiWeb["Web 实现<br/>src/api-web.ts"]
end
subgraph "Rust 后端"
MainRs["GUI 入口<br/>src-tauri/src/main.rs"]
LibRs["库与 Tauri 命令注册<br/>src-tauri/src/lib.rs"]
MainServer["Web 服务入口<br/>src-tauri/src/main_server.rs"]
WebMod["Axum 路由与状态<br/>src-tauri/src/web.rs"]
end
subgraph "构建与配置"
Cargo["Cargo.toml<br/>特性与二进制定义"]
TauriConf["tauri.conf.json<br/>窗口/安全/打包"]
Vite["vite.config.ts<br/>dev:1420"]
ViteWeb["vite.config.web.ts<br/>别名替换"]
Pkg["package.json<br/>脚本与依赖"]
end
UI --> ApiTs
ApiTs --> ApiTauri
ApiTs --> ApiWeb
ApiTauri --> MainRs
MainRs --> LibRs
MainServer --> WebMod
Cargo --> MainRs
Cargo --> MainServer
TauriConf --> MainRs
Vite --> MainRs
ViteWeb --> ApiWeb
Pkg --> Vite
```

**图表来源**
- [src-tauri/src/main.rs:4-15](file://src-tauri/src/main.rs#L4-L15)
- [src-tauri/src/lib.rs:64-191](file://src-tauri/src/lib.rs#L64-L191)
- [src-tauri/src/main_server.rs:39-133](file://src-tauri/src/main_server.rs#L39-L133)
- [src-tauri/src/web.rs:86-117](file://src-tauri/src/web.rs#L86-L117)
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src/api-tauri.ts:1-182](file://src/api-tauri.ts#L1-L182)
- [src/api-web.ts:1-655](file://src/api-web.ts#L1-L655)
- [vite.config.ts:1-15](file://vite.config.ts#L1-L15)
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)
- [package.json:1-39](file://package.json#L1-L39)

**章节来源**
- [src-tauri/Cargo.toml:1-48](file://src-tauri/Cargo.toml#L1-L48)
- [src-tauri/tauri.conf.json:1-46](file://src-tauri/tauri.conf.json#L1-L46)
- [vite.config.ts:1-15](file://vite.config.ts#L1-L15)
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)
- [package.json:1-39](file://package.json#L1-L39)

## 核心组件
- Tauri GUI 入口 main.rs：根据 gui 特性决定是否启动 Tauri 应用；否则提示使用 headless 模式。
- 库 lib.rs：暴露 AppState、数据库初始化、调度器状态、Tauri Builder 初始化、命令注册、后台自动推进循环等。
- Web 服务 main_server.rs：独立 Axum HTTP 服务，负责静态资源托管、鉴权中间件、WebSocket 广播、调度器与指标循环、Codex 代理嵌入。
- Web 路由 web.rs：REST 接口、鉴权、群组/消息/成员/营销/运维等逻辑，以及 WebSocket 心跳与在线状态。
- 前端 API 抽象：
  - api.ts：统一对外 API，桌面模式走 invoke，Web 模式被别名替换为 api-web.ts。
  - api-tauri.ts：桌面模式具体实现，直接 invoke Rust 命令。
  - api-web.ts：Web 模式具体实现，使用 fetch 与 WebSocket 访问后端。

**章节来源**
- [src-tauri/src/main.rs:1-16](file://src-tauri/src/main.rs#L1-L16)
- [src-tauri/src/lib.rs:55-196](file://src-tauri/src/lib.rs#L55-L196)
- [src-tauri/src/main_server.rs:1-134](file://src-tauri/src/main_server.rs#L1-L134)
- [src-tauri/src/web.rs:86-117](file://src-tauri/src/web.rs#L86-L117)
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src/api-tauri.ts:1-182](file://src/api-tauri.ts#L1-L182)
- [src/api-web.ts:1-655](file://src/api-web.ts#L1-L655)

## 架构总览
系统支持两种运行形态：
- GUI 桌面模式：Tauri 进程承载 WebView，前端通过 @tauri-apps/api/core.invoke 调用 Rust 命令，数据落盘 SQLite，后台任务由 tokio 驱动。
- 无头 Web 模式：独立的 axum 服务，提供 REST + WebSocket，前端通过浏览器访问，JWT 鉴权，静态资源由 OHMYWORKPANEL_WEB_DIST 指定。

```mermaid
sequenceDiagram
participant Dev as "开发者"
participant Tauri as "Tauri CLI"
participant Vite as "Vite Dev Server"
participant App as "ohMyWorkPanel (GUI)"
participant Frontend as "React 前端"
participant Backend as "Rust 后端(lib.rs)"
Dev->>Tauri : 执行 tauri dev / build
Tauri->>Vite : 启动 dev server(127.0.0.1 : 1420)
Tauri->>App : 编译并运行 GUI 二进制
App->>Backend : 初始化数据库/状态/命令
App->>Frontend : 加载 http : //127.0.0.1 : 1420
Frontend->>Backend : invoke("bootstrap"/其他命令)
Backend-->>Frontend : 返回结果
```

**图表来源**
- [vite.config.ts:5-14](file://vite.config.ts#L5-L14)
- [src-tauri/tauri.conf.json:6-11](file://src-tauri/tauri.conf.json#L6-L11)
- [src-tauri/src/lib.rs:64-191](file://src-tauri/src/lib.rs#L64-L191)
- [src/api-tauri.ts:13-182](file://src/api-tauri.ts#L13-L182)

## 详细组件分析

### GUI 模式启动流程
- 二进制入口 main.rs：
  - 在 Windows release 下隐藏控制台窗口。
  - 当启用 gui 特性时，调用 ohmyworkpanel_lib::run()。
  - 未启用 gui 特性时，打印提示并退出。
- 库 run() 函数 lib.rs：
  - 初始化 Tauri Builder，注册 dialog 插件。
  - setup 中创建应用数据目录、SQLite 数据库路径、初始化数据库。
  - 构造 AppState，包含 db_path、取消标志集合、调度组集合、直播会话映射。
  - 构造 SchedulerState，注入 EventSender(Tauri)、cancellations、scheduling_groups、live_sessions。
  - 启动 goals 自动推进后台循环（每 10 秒）。
  - 注册大量 Tauri 命令（群组、消息、成员、版本、营销、运维、日志、OCR、设置等）。
  - 最终 run(tauri::generate_context!()) 启动 Tauri 应用。

```mermaid
flowchart TD
Start(["main.rs 入口"]) --> CheckFeature{"是否启用 gui 特性?"}
CheckFeature --> |是| RunLib["lib.rs::run()"]
CheckFeature --> |否| Exit["输出提示并退出"]
RunLib --> InitBuilder["初始化 Tauri Builder 与插件"]
InitBuilder --> Setup["setup: 创建数据目录/初始化 DB"]
Setup --> BuildState["构造 AppState/SchedulerState"]
BuildState --> SpawnLoop["启动 goals 自动推进循环"]
SpawnLoop --> RegisterCmds["注册 Tauri 命令集"]
RegisterCmds --> Launch["run(generate_context) 启动应用"]
```

**图表来源**
- [src-tauri/src/main.rs:4-15](file://src-tauri/src/main.rs#L4-L15)
- [src-tauri/src/lib.rs:64-191](file://src-tauri/src/lib.rs#L64-L191)

**章节来源**
- [src-tauri/src/main.rs:1-16](file://src-tauri/src/main.rs#L1-L16)
- [src-tauri/src/lib.rs:64-191](file://src-tauri/src/lib.rs#L64-L191)

### Web 模式启动流程
- 二进制入口 main_server.rs：
  - 确定数据目录优先级：环境变量 OHMYWORKPANEL_DATA_DIR > 平台默认（Windows APPDATA，Unix HOME/.local/share/ohmyworkpanel）。
  - 初始化数据库，幂等重放 Agent 配置，重载 CLI adapter manifests。
  - 创建 broadcast channel，构造 web::AppState（db_path、tx、sched、presence）。
  - 启动 scheduler 后台、goals 自动推进、keepalive、metrics、Cursor 模型同步、Codex 代理。
  - 构建 Axum Router，挂载 CORS、SPA fallback、HTML no-cache 中间件。
  - 监听 0.0.0.0:OHMYWORKPANEL_PORT（默认 8080），记录启动日志。

```mermaid
flowchart TD
SStart(["main_server.rs 入口"]) --> ResolveDataDir["解析数据目录(OHMYWORKPANEL_DATA_DIR/平台默认)"]
ResolveDataDir --> InitDB["初始化数据库"]
InitDB --> AutoApply["Agent 配置自动应用/重载 manifest"]
AutoApply --> BuildState["构造 web::AppState 与 SchedulerState"]
BuildState --> StartBackground["启动后台任务(scheduler/goals/keepalive/metrics/model-catalog/codex-proxy)"]
StartBackground --> BuildRouter["构建 Axum Router(CORS/SPA/no-cache)"]
BuildRouter --> BindPort["绑定 0.0.0.0:OHMYWORKPANEL_PORT"]
BindPort --> Serve["axum::serve 启动服务"]
```

**图表来源**
- [src-tauri/src/main_server.rs:40-133](file://src-tauri/src/main_server.rs#L40-L133)

**章节来源**
- [src-tauri/src/main_server.rs:1-134](file://src-tauri/src/main_server.rs#L1-L134)

### 桌面与 Web 模式的差异处理
- 前端 API 抽象：
  - api.ts：声明 requiresAuth=false，verify 返回桌面身份，所有业务方法封装为 invoke(...)。
  - api-tauri.ts：桌面模式实现，直接 invoke Rust 命令；部分功能标记为仅 Web 可用（抛出错误）。
  - api-web.ts：Web 模式实现，使用 fetch 访问 /api/*，并通过 WebSocket 连接 /ws?token=...；requiresAuth=true，维护 JWT。
- Vite 别名：
  - vite.config.web.ts 将 @tauri-apps/api/core、plugin-dialog、event 替换为 src/stubs/*。
  - 将相对导入 ../api 或 ./api 统一替换为 src/api-web.ts，确保 Web 构建不使用 Tauri 模块。

```mermaid
graph LR
ApiTs["src/api.ts"] --> |桌面模式| ApiTauri["src/api-tauri.ts"]
ApiTs --> |Web 模式| ApiWeb["src/api-web.ts"]
ViteWeb["vite.config.web.ts"] --> Alias1["@tauri-apps/* -> src/stubs/*"]
ViteWeb --> Alias2["./api -> src/api-web.ts"]
```

**图表来源**
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src/api-tauri.ts:1-182](file://src/api-tauri.ts#L1-L182)
- [src/api-web.ts:1-655](file://src/api-web.ts#L1-L655)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)

**章节来源**
- [src/api.ts:1-244](file://src/api.ts#L1-L244)
- [src/api-tauri.ts:1-182](file://src/api-tauri.ts#L1-L182)
- [src/api-web.ts:1-655](file://src/api-web.ts#L1-L655)
- [vite.config.web.ts:1-37](file://vite.config.web.ts#L1-L37)

### 平台兼容性设计
- Windows GUI 行为：
  - main.rs 在 Windows release 下隐藏控制台窗口，便于桌面体验。
  - tauri.conf.json 中 bundle.windows.webviewInstallMode 使用 offlineInstaller，NSIS 安装模式 currentUser。
- 数据目录跨平台：
  - GUI 模式：app_data_dir 作为数据根，SQLite 文件 ohmyworkpanel.sqlite3。
  - Web 模式：优先 OHMYWORKPANEL_DATA_DIR，其次 Windows APPDATA\ohmyworkpanel，Unix HOME/.local/share/ohmyworkpanel。
- 前端构建：
  - Vite dev server 固定 127.0.0.1:1420，避免跨域问题。
  - Web 构建通过别名屏蔽 Tauri 模块，保证纯浏览器环境可运行。

**章节来源**
- [src-tauri/src/main.rs:1-2](file://src-tauri/src/main.rs#L1-L2)
- [src-tauri/tauri.conf.json:27-44](file://src-tauri/tauri.conf.json#L27-L44)
- [src-tauri/src/lib.rs:68-74](file://src-tauri/src/lib.rs#L68-L74)
- [src-tauri/src/main_server.rs:41-51](file://src-tauri/src/main_server.rs#L41-L51)
- [vite.config.ts:5-14](file://vite.config.ts#L5-L14)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)

## 依赖与特性开关分析
- Cargo 特性：
  - default = ["gui"]，默认启用 gui。
  - gui 特性启用 tauri、tauri-plugin-dialog、tauri-build。
  - 二进制：
    - ohmyworkpanel：src/main.rs（GUI）。
    - ohmyworkpanel-server：src/main_server.rs（Web）。
- 运行时依赖：
  - tokio、axum、tower-http、rusqlite、jsonwebtoken、argon2、aes-gcm 等。
- Tauri 配置：
  - productName、version、identifier、build.devUrl、frontendDist、app.windows、security.csp、bundle.targets。
- 前端依赖：
  - @tauri-apps/api、@tauri-apps/plugin-dialog、react、react-dom。
  - scripts：dev/build/build:web/tauri/lint/test 等。

```mermaid
classDiagram
class CargoToml {
+features : ["default","gui"]
+binaries : ["ohmyworkpanel","ohmyworkpanel-server"]
+dependencies : ["tokio","axum","rusqlite",...]
}
class TauriConf {
+productName
+version
+identifier
+build.devUrl
+app.windows
+bundle.targets
}
class PackageJson {
+scripts.dev
+scripts.build
+scripts.build : web
+dependencies["@tauri-apps/api"]
}
CargoToml --> TauriConf : "构建产物关联"
PackageJson --> TauriConf : "Vite/Tauri 集成"
```

**图表来源**
- [src-tauri/Cargo.toml:1-48](file://src-tauri/Cargo.toml#L1-L48)
- [src-tauri/tauri.conf.json:1-46](file://src-tauri/tauri.conf.json#L1-L46)
- [package.json:1-39](file://package.json#L1-L39)

**章节来源**
- [src-tauri/Cargo.toml:1-48](file://src-tauri/Cargo.toml#L1-L48)
- [src-tauri/tauri.conf.json:1-46](file://src-tauri/tauri.conf.json#L1-L46)
- [package.json:1-39](file://package.json#L1-L39)

## 性能与可观测性
- 后台任务：
  - goals 自动推进循环（每 10 秒）。
  - keepalive 保活循环。
  - metrics 性能指标采集。
  - Cursor 模型同步循环。
- 事件通道：
  - Web 模式使用 broadcast channel 推送 ChatEvent，WebSocket 客户端订阅。
  - GUI 模式通过 Tauri event 发送事件。
- 请求追踪：
  - Web 模式 request_id_middleware 生成 X-Request-Id，便于链路追踪。
- 日志：
  - 启动时通过 logger::info 记录服务地址与状态。

**章节来源**
- [src-tauri/src/lib.rs:81-94](file://src-tauri/src/lib.rs#L81-L94)
- [src-tauri/src/main_server.rs:85-96](file://src-tauri/src/main_server.rs#L85-L96)
- [src-tauri/src/web.rs:147-163](file://src-tauri/src/web.rs#L147-L163)
- [src-tauri/src/main_server.rs:124-131](file://src-tauri/src/main_server.rs#L124-L131)

## 故障排查指南
- GUI 模式无法启动：
  - 确认已启用 gui 特性；若未启用，会提示使用 ohmyworkpanel-server。
  - 检查 tauri.conf.json 中 devUrl 与 Vite dev server 端口一致（1420）。
- Web 模式端口冲突：
  - 修改 OHMYWORKPANEL_PORT 环境变量以更换监听端口。
- 数据目录权限问题：
  - 检查 OHMYWORKPANEL_DATA_DIR 是否存在且可写；或在 Windows 下检查 APPDATA\ohmyworkpanel。
- 前端无法连接后端：
  - Web 模式需确保 /api/* 与 /ws 可达；检查 CORS 与鉴权 token。
  - 桌面模式需确认 invoke 命令已注册于 lib.rs。
- 静态资源缓存导致旧壳：
  - Web 模式 HTML 响应强制 no-store/no-cache，避免浏览器缓存 index.html。

**章节来源**
- [src-tauri/src/main.rs:9-15](file://src-tauri/src/main.rs#L9-L15)
- [src-tauri/src/main_server.rs:106-122](file://src-tauri/src/main_server.rs#L106-L122)
- [src-tauri/src/main_server.rs:18-37](file://src-tauri/src/main_server.rs#L18-L37)
- [src-tauri/src/lib.rs:97-189](file://src-tauri/src/lib.rs#L97-L189)

## 结论
本系统通过 Tauri 2.8 与 Axum 双入口实现了“桌面 GUI + 无头 Web”的统一能力面：
- GUI 模式适合本地桌面体验，直接操作 SQLite 与系统能力。
- Web 模式适合多端访问与远程部署，提供 REST + WebSocket 与 JWT 鉴权。
- 通过 Cargo 特性与 Vite 别名，前后端在不同构建目标下保持 API 一致性。
- 后台任务与可观测性贯穿两种模式，保障自动化与可维护性。

## 附录：配置选项说明
- Cargo 特性与二进制：
  - features.default：["gui"]
  - features.gui：启用 Tauri GUI 相关依赖。
  - [[bin]]：ohmyworkpanel（GUI）、ohmyworkpanel-server（Web）。
- Tauri 配置（tauri.conf.json）：
  - productName/version/identifier：应用标识。
  - build.beforeDevCommand/beforeBuildCommand：pnpm dev/build。
  - build.devUrl：http://127.0.0.1:1420。
  - app.windows：窗口尺寸与最小尺寸。
  - security.csp：内容安全策略。
  - bundle.targets：nsis；Windows webviewInstallMode.offlineInstaller；NSIS installMode.currentUser。
- 环境变量：
  - OHMYWORKPANEL_DATA_DIR：Web 模式数据目录。
  - OHMYWORKPANEL_PORT：Web 模式监听端口（默认 8080）。
  - OHMYWORKPANEL_WEB_DIST：Web 模式静态资源目录（默认 ../dist）。
- Vite 配置：
  - vite.config.ts：server.port=1420，strictPort=true，host="127.0.0.1"。
  - vite.config.web.ts：alias 替换 @tauri-apps/* 与 ./api。

**章节来源**
- [src-tauri/Cargo.toml:9-48](file://src-tauri/Cargo.toml#L9-L48)
- [src-tauri/tauri.conf.json:1-46](file://src-tauri/tauri.conf.json#L1-L46)
- [src-tauri/src/main_server.rs:41-51](file://src-tauri/src/main_server.rs#L41-L51)
- [src-tauri/src/main_server.rs:106-122](file://src-tauri/src/main_server.rs#L106-L122)
- [vite.config.ts:5-14](file://vite.config.ts#L5-L14)
- [vite.config.web.ts:15-34](file://vite.config.web.ts#L15-L34)