## 1. 构建系统总览

ohMyWorkPanel 采用 **pnpm workspace**（单包）+ **Vite 7**（前端）+ **Tauri 2**（桌面宿主，Rust）的混合构建管线：

- 前端 React 应用通过 `vite.config.ts` 构建为静态资源输出到 `dist/`。
- Rust 后端位于 `src-tauri/`，以 `Cargo.toml` 管理依赖，同时暴露 `ohmyworkpanel-server`（纯 axum HTTP 服务）和 `ohmyworkpanel`（Tauri GUI）两个二进制目标。
- Tauri 在 `beforeBuildCommand` 中调用 `pnpm build`，再打包 NSIS 安装器（Windows）。
- CI 使用 GitHub Actions（`.github/workflows/pr-stability.yml`），在 Linux 上执行质量门禁，在 Windows 上构建安装包。

版本号由三处同步维护：`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`，当前均为 `2.1.2`。

## 2. 关键文件

| 文件 | 作用 |
|---|---|
| `package.json` | 定义 `dev` / `build` / `build:web` / `test` / `lint` / `check:colors` / `test:gate` 等脚本入口 |
| `vite.config.ts` | Vite 配置：React 插件、端口 `127.0.0.1:1420`、`envPrefix=["VITE_","TAURI_"]`、vitest 排除 `output/` 与 `target/` |
| `vite.config.web.ts` | Web-only 构建配置（`pnpm build:web`） |
| `pnpm-workspace.yaml` | 仅启用 `esbuild` 加速构建 |
| `src-tauri/Cargo.toml` | Rust crate 定义，`features = { default: ["gui"] }`，`lib` 同时产出 `staticlib` / `cdylib` / `rlib`；`[[bin]]` 声明 `ohmyworkpanel` 与 `ohmyworkpanel-server` |
| `src-tauri/build.rs` | 条件编译时调用 `tauri_build::build()` |
| `src-tauri/tauri.conf.json` | Tauri 2 配置：`productName=ohMyWorkPanel`、`identifier=com.ohmyworkpanel.app`、`frontendDist=../dist`、`beforeDevCommand=pnpm dev`、`bundle.targets=["nsis"]` |
| `.github/workflows/pr-stability.yml` | PR 稳定性门禁：Linux 构建 + 测试 + Rust check；Windows 构建安装包 |
| `scripts/test-gate.sh` | 统一质量门禁脚本（AI harness → color purity → lint → build → web build → vitest → cargo fmt/clippy → lib test → extension purity） |
| `scripts/check-ssot.sh` | 校验 `package.json` / `Cargo.toml` / `tauri.conf.json` 版本号一致，并检查 git tag 与 `docs/version-pipeline.md` |
| `scripts/release-layout.sh` | 定义生产/金丝雀 slot 路径（`/opt/ohmyworkpanel/{prod,canary}`）、端口（8080/8081）、数据目录与二进制位置 |
| `scripts/deploy-canary.sh` / `promote-canary.sh` / `freeze-prod.sh` / `approve-prod-release.sh` | 金丝雀发布、灰度提升、生产冻结、审批流程脚本 |
| `deploy/systemd/*.service` | systemd 单元，部署 ohMyWorkPanel 各进程（主服务、代理、watchdog、canary、codex-proxy） |

## 3. 架构与约定

### 3.1 前端构建
- `pnpm build` 先跑 `tsc -b`（类型检查），再 `vite build`（默认 Tauri 模式）。
- `pnpm build:web` 走 `vite.config.web.ts`，用于独立 Web 部署。
- 开发服务器固定监听 `127.0.0.1:1420`，Tauri 的 `devUrl` 与之对齐。
- Vitest 运行参数为 `--pool=forks --maxWorkers=1`（避免 Wasm 并发问题）。

### 3.2 Rust 构建
- `cargo check --all-features` 在 CI 中验证所有 feature 组合。
- `cargo clippy --all-targets --all-features -- -D warnings` 作为强制 lint。
- `cargo fmt --all -- --check` 强制格式。
- 库测试以 `--no-default-features --lib` 在无 GUI feature 下隔离运行，并通过 `ulimit -v 1800000` 限制内存。
- `src-tauri/target/release/ohmyworkpanel-server` 是服务端二进制产物路径，被 `release-layout.sh` 引用。

### 3.3 Tauri 打包
- `pnpm tauri build` 触发 `beforeBuildCommand=pnpm build`，将 `dist/` 嵌入 NSIS 安装包。
- 仅配置 `targets=["nsis"]`，Windows 专用安装器，`installMode=currentUser`，WebView 使用 `offlineInstaller`。

### 3.4 版本 SSOT
`scripts/check-ssot.sh` 强制要求三个位置的版本号完全一致：
```
package.json.version == src-tauri/Cargo.toml.version == src-tauri/tauri.conf.json.version
```
不一致直接 fail；git tag 与 `docs/version-pipeline.md` 登记不一致仅 warn。

### 3.5 CI 流水线（PR 门禁）
`.github/workflows/pr-stability.yml` 定义两阶段 job：
1. `quality`（ubuntu-latest）：安装 Linux 构建依赖（`libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`、`libsoup-3.0-dev`、`libsqlite3-dev`）→ pnpm install → AI harness → test gate → Rust check → SSOT 校验。
2. `windows-package`（windows-latest，依赖 quality）：pnpm install → `pnpm tauri build`。

CI 使用 `pnpm/action-setup@v4` with `version: 10`，Node 22，Rust stable。

### 3.6 金丝雀与生产发布
- `scripts/release-layout.sh` 定义双 slot 布局：`/opt/ohmyworkpanel/prod` 与 `/opt/ohmyworkpanel/canary`，分别监听 8080/8081，数据目录分离（`data` vs `data-canary`）。
- `scripts/deploy-canary.sh` → `scripts/promote-canary.sh` → `scripts/freeze-prod.sh` 构成发布流水线。
- `scripts/approve-prod-release.sh` 与 `scripts/lib/prod-approval.sh` 提供生产变更审批门控。
- systemd 单元按进程拆分：`ohmyworkpanel.service`（主服务）、`ohmyworkpanel-proxy.service`、`ohmyworkpanel-codex-proxy.service`、`ohmyworkpanel-watchdog.service`（配合 `.timer` 定时重启）、`ohmyworkpanel-canary.service`。

## 4. 约定与约束

- **版本号必须三处一致**：`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`，由 `scripts/check-ssot.sh` 在 CI 中强制执行（fail）。参考项（git tag、`docs/version-pipeline.md`）仅 warn。
- **质量门禁不可跳过**：`scripts/test-gate.sh` 默认 fail-closed，仅当环境变量 `OHMYWORKPANEL_SKIP_TEST_GATE=1` 时才放行（break-glass 通道）。
- **Rust 代码风格与 lint 强制**：`cargo fmt --check` 与 `cargo clippy -- -D warnings` 均作为 gate 步骤失败即阻断。
- **前端构建产物路径固定**：Tauri 期望 `frontendDist=../dist`，Vite 默认输出 `dist/`；Web 构建走独立 config `vite.config.web.ts`。
- **开发服务器端口固定**：Vite 锁定 `127.0.0.1:1420`，Tauri `devUrl` 与之严格对应。
- **CI 环境依赖固定**：Linux 构建需预装 GTK/WebKit/sqlite 相关系统库；Node 22 + pnpm 10 + Rust stable。
- **Windows 安装包目标单一**：仅 `nsis`，无 Wix 或 AppImage 等其他 target。
- **ESBuild 加速**：`pnpm-workspace.yaml` 显式允许 `esbuild: true` 以提升构建速度。