## 概述

ohMyWorkPanel 是一个多语言仓库，使用两套独立的包管理器分别管理前端（JavaScript/TypeScript）与后端（Rust）的第三方依赖：

- **前端**：pnpm workspace + pnpm-lock.yaml
- **后端**：Cargo (Rust) + Cargo.lock

仓库根目录只有一个 `package.json`，没有子 workspace 包，因此当前并非真正的 monorepo；`pnpm-workspace.yaml` 仅用于启用 esbuild 构建。

## 关键文件

- `package.json` — 前端依赖声明、脚本入口、版本信息
- `pnpm-lock.yaml` — pnpm 锁文件（锁定所有依赖树精确版本）
- `pnpm-workspace.yaml` — pnpm workspace 配置（仅开启 `allowBuilds.esbuild: true`）
- `.pnpm-store/v11/` — pnpm 全局内容地址存储（CAS），按 SHA-256 哈希分片存放已解析的包内容
- `src-tauri/Cargo.toml` — Rust crate 依赖声明、features、bin 定义
- `src-tauri/Cargo.lock` — Cargo 锁文件
- `node_modules/` — pnpm 安装的依赖（通过 symlink/hardlink 方式安装）

## 前端依赖管理（pnpm）

### 依赖声明

`package.json` 将依赖分为两类：

- **运行时依赖** (`dependencies`)：`@tauri-apps/api` (^2.8.0)、`@tauri-apps/plugin-dialog` (^2.2.0)、`react` (^19.1.0)、`react-dom` (^19.1.0)
- **开发依赖** (`devDependencies`)：Vite 7、TypeScript 5.8、ESLint 10、Vitest 3、Tauri CLI 2.8、React 类型定义等

所有依赖均使用 `^` 语义化版本范围，允许 pnpm 在满足兼容性的前提下升级次版本。

### 工作区与缓存

- `pnpm-workspace.yaml` 只启用了 `allowBuilds.esbuild: true`，未定义任何 workspace packages，说明当前是单包项目但保留了 workspace 扩展能力。
- `.pnpm-store/v11/` 下按两字符前缀目录组织大量以 SHA-256 命名的内容对象，这是 pnpm 的内容寻址存储（Content Addressable Store, CAS）。该目录体积庞大，不应提交到版本库。
- `pnpm-lock.yaml` 作为锁文件存在，确保团队和 CI 安装得到完全一致的依赖树。

### 私有源与镜像

仓库中未发现 `.npmrc`、`.pnpmrc`、`registry` 或 `@ohmyworkpanel` 私有命名空间引用，也未发现 GOPRIVATE 类配置。依赖全部来自公共 npm registry。

### 脚本约定

`package.json` scripts 定义了统一的依赖操作入口：

- `pnpm dev` → `vite`
- `pnpm build` → `tsc -b && vite build`
- `pnpm build:web` → `vite build --config vite.config.web.ts`
- `pnpm tauri` → `tauri`（转发给 Tauri CLI）
- `pnpm test` → `vitest run`
- `pnpm check:colors` → `scripts/check-color-purity.mjs`
- `pnpm check:ai` / `pnpm submit:ai` → AI 贡献门禁脚本

## 后端依赖管理（Cargo）

### 依赖声明

`src-tauri/Cargo.toml` 定义了 Rust 侧依赖：

- **核心运行时**：`tokio`（异步运行时）、`axum`（HTTP/WebSocket 框架）、`tower-http`（CORS、静态文件）
- **持久化**：`rusqlite`（SQLite，带 `bundled` feature 以自带 SQLite 源码编译）
- **序列化**：`serde` + `serde_json`
- **安全**：`argon2`（密码哈希）、`aes-gcm`（对称加密）、`jsonwebtoken`（JWT，启用 `rust_crypto` feature）
- **工具**：`chrono`、`uuid`、`base64`、`futures-util`、`rand_core`
- **可选依赖**：`tauri`、`tauri-plugin-dialog`、`tauri-build` 通过 `[features]` 中的 `gui` feature 控制是否启用

### Features 约束

```toml
[features]
default = ["gui"]
gui = ["tauri", "tauri-plugin-dialog", "tauri-build"]
```

默认启用 `gui` feature，使二进制同时包含桌面端 GUI 逻辑；若禁用 `gui`，则仅编译服务端模式（`main_server.rs` 对应的 `ohmyworkpanel-server` bin）。

### 多目标 crate-type

```toml
[lib]
crate-type = ["staticlib", "cdylib", "rlib"]
```

同时输出静态库、动态库和 Rust 库，便于 Tauri 在不同平台链接。

### 两个二进制目标

- `[[bin]] ohmyworkpanel` → `src/main.rs`（Tauri 桌面应用）
- `[[bin]] ohmyworkpanel-server` → `src/main_server.rs`（独立 HTTP 服务器）

### 锁文件

`src-tauri/Cargo.lock` 锁定所有 Rust 依赖的精确版本，保证跨机器一致构建。

## 架构与约定

1. **前后端依赖解耦**：前端依赖集中在根 `package.json`，后端依赖集中在 `src-tauri/Cargo.toml`，两者互不感知对方的依赖树。
2. **版本策略**：pnpm 依赖使用 `^` 语义化版本范围；Rust 依赖多数使用精确主版本号（如 `chrono = "0.4"`、`serde = "1"`），少数使用完整版本（如 `axum = "0.8.9"`、`jsonwebtoken = "10.4.0"`）。
3. **无 vendoring**：未使用 `pnpm pack` 产物或 Git submodule 方式引入第三方代码；所有依赖通过包管理器从公共 registry 拉取。
4. **无私有仓库**：未发现私有 npm registry、GitHub Packages 或 crates.io 私有 mirror 的配置。
5. **CI 一致性**：`pnpm-lock.yaml` 与 `Cargo.lock` 应随依赖变更一并提交，以确保 CI 与本地环境一致。
6. **构建产物隔离**：`node_modules/`、`.pnpm-store/`、`src-tauri/target/`、`dist/` 等均为构建产物，不应纳入版本控制。

## 约束与规则

- 新增前端依赖需通过 `pnpm add` 并更新 `package.json` 与 `pnpm-lock.yaml`。
- 新增 Rust 依赖需编辑 `src-tauri/Cargo.toml` 并通过 `cargo build` 生成新的 `Cargo.lock`。
- 需要条件编译的功能（如 Tauri GUI 相关能力）应通过 Cargo features 声明，而非直接放入 `[dependencies]`。
- 当前仓库不是 pnpm workspace monorepo（`pnpm-workspace.yaml` 未声明 packages），如需拆分子包需在 workspace 中显式注册。
- 未发现对依赖进行安全审计（如 `pnpm audit`、`cargo audit`）的脚本或 CI 步骤。