# CI 与构建产出件

主流水线：[.github/workflows/pr-stability.yml](../.github/workflows/pr-stability.yml)。

## 触发方式

- Pull Request → main：执行质量门禁，并构建 Web/Server 与 Windows Desktop 产出件。
- Push → main 或 release/**：执行同一套门禁和构建。
- workflow_dispatch：可从 GitHub Actions 页面手动执行。

PR 和持续集成构建产物保留 14 天；它们是验证产物，不是正式版本发布。正式 Release / Tag 自动发布将在后续阶段接入。

## 质量门禁

`Build, test, and Rust checks` 复用仓库现有 `pnpm run test:gate`，并额外执行 Rust all-features 编译检查、版本与文档 SSOT 检查。门禁覆盖前端 lint/build/test、Web build、Rust fmt/clippy/lib tests、AI Harness 和 Extension Host Purity。

Linux Server 与 Windows Desktop 打包仅在质量门禁成功后执行。

## 产出件

| Artifact | 内容 |
| --- | --- |
| `ohmyworkpanel-web-dist-linux-x64` | Web 静态资源归档 |
| `ohmyworkpanel-web-server-linux-x64` | Linux Server + Web 完整自托管部署包 |
| `ohmyworkpanel-linux-build-metadata` | manifest.json 与 SHA256SUMS |
| `ohmyworkpanel-windows-x64-setup` | Tauri NSIS 安装程序 |

在对应 GitHub Actions run 的 **Artifacts** 区域下载。

## Linux Web + Server 部署

解压 `ohmyworkpanel-web-server-linux-x64.tar.gz`，进入 `ohMyWorkPanel-linux-x64`，执行：

```bash
./scripts/start.sh
```

默认监听 `0.0.0.0:8080`。支持以下环境变量：

- `OHMYWORKPANEL_PORT`：监听端口，默认 8080。
- `OHMYWORKPANEL_DATA_DIR`：SQLite 数据目录；默认 `$XDG_DATA_HOME/ohmyworkpanel`，未设置 XDG 时为 `$HOME/.local/share/ohmyworkpanel`。
- `OHMYWORKPANEL_WEB_DIST`：Web 静态资源目录；默认使用部署包内的 `web/`。

建议生产部署使用 systemd 等进程管理器运行，不要把 SQLite 数据目录放在部署包目录内。部署包不包含外部 Agent CLI、CLI 登录态、密钥或用户数据库。

## 当前边界

- Linux Server 目标为 x86_64 / glibc Ubuntu Runner；尚未承诺 musl、ARM64 或其他发行版 ABI 兼容。
- Windows 交付当前仅包含 Tauri NSIS Desktop 安装程序；Windows Server 产物暂不生成。
- macOS Desktop、代码签名、自动 GitHub Release、Nightly E2E 属于后续阶段。
