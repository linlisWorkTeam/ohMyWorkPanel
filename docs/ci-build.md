# CI 与构建产出件

主流水线：[.github/workflows/pr-stability.yml](../.github/workflows/pr-stability.yml)。

## 确定性验收

PR 以事件中的 base SHA 对比被检出的合并结果。推送使用 before SHA，新分支和手动运行检查整棵树。显式基线不可读时门禁失败。三项 Linux 隔离测试逐项核对名称和实际通过数量。分支保护沿用已有质量和 Windows 检查名，Linux 交付也必须成功。

在干净检出上运行 `pnpm run check:ai` 和 `pnpm run test:gate`。本地门禁包含故障注入，CI 额外执行 Linux 隔离、打包和浏览器检查。真实 CLI 和线上数据不参与验收。详见[测试策略](testing-strategy.md)。

## Linux 构建依赖来源

质量检查安装 GTK、WebKitGTK、Xvfb 等依赖时，更新和安装两条 APT 命令共用运行器的 `/etc/apt/sources.list.d/ubuntu.sources`。命令只读取这份配置，保留 Ubuntu 镜像、安全更新与签名校验。运行器预装的第三方源不参与这一步。配置缺失、为空或索引更新失败时，先检查运行器镜像与 Ubuntu 镜像连通性。不要忽略更新错误或关闭签名校验。

## 触发方式

- Pull Request → main：执行质量门禁，并构建 Web/Server、Linux 桌面与 Windows 桌面产出件。
- Push → main 或 release/**：执行同一套门禁和构建。
- workflow_dispatch：可从 GitHub Actions 页面手动执行。

PR 和持续集成构建产物保留 14 天；它们是验证产物，不是正式版本发布。正式 Release / Tag 自动发布将在后续阶段接入。

## 质量门禁

`Project gate and Linux isolation` 复用仓库现有 `pnpm run test:gate`，并额外执行 Rust all-features 编译检查、版本与文档 SSOT 检查。门禁覆盖前端 lint/build/test、Web build、Rust fmt/clippy/lib tests、AI Harness 和 Extension Host Purity。

Linux 桌面在质量任务内分开构建交互测试程序和正式前端的可执行程序。前者验证管理员创建和重启，后者解包后验证等待创建管理员，归档不含测试探针。Linux Server 与 Windows Desktop 打包仅在质量门禁成功后并行执行。`Build, test, and Rust checks` 保留既有分支保护名称，等待质量门禁和两项打包全部成功。任一依赖失败、取消或跳过都无法通过。

## 复现与证据

Node 版本来自 `.node-version`，pnpm 来自 `package.json`，Rust 来自 `rust-toolchain.toml`。在仓库根目录使用 rustup、Git Bash 或 Bash、GNU tar、gzip、ripgrep 和 Python 3。CI 锁定 Action 提交和系统镜像系列。宿主镜像补丁、系统包仓库、WebView2 下载仍可能变化。

```bash
pnpm install --frozen-lockfile
pnpm run check:ai
pnpm run test:gate
# Linux x64，安装浏览器及系统依赖后验证实际交付包
pnpm exec playwright-core install --with-deps chromium --only-shell
bash scripts/ci/rebuild-linux.sh
```

Linux 在两个独立的 Cargo 构建目录中先后编译，并清空前端构建输出。归档固定顺序、属主、时间和 gzip 头。清单的 `built_at` 使用源码提交时间，可由 `SOURCE_DATE_EPOCH` 指定。比较范围是同一提交、构建类型及工具链下的 Web 和 Linux Server 压缩包，不含 GitHub 外层 ZIP。Windows 校验当次安装包及清单，尚未保证 NSIS 跨次字节一致。

`output/ci/suite.json` 记录两套单测的通过数和工具版本，单项记录见 `vitest.json`、`rust.log` 和各 Linux 专项日志。该报告仅覆盖运行到的步骤，合并以必需检查状态为准。

## 产出件

| Artifact | 内容 |
| --- | --- |
| `gate-evidence` | 测试报告、工具链与专项日志 |
| `ohmyworkpanel-web-dist-linux-x64` | Web 静态资源归档 |
| `ohmyworkpanel-web-server-linux-x64` | Linux Server + Web 完整自托管部署包 |
| `ohmyworkpanel-linux-build-metadata` | manifest.json、first-build.sha256 与 SHA256SUMS |
| `ohmyworkpanel-desktop-linux-x64` | 可直接启动的 Linux 桌面程序压缩包与 SHA256SUMS |
| `ohmyworkpanel-windows-x64-setup` | Tauri NSIS 安装程序、清单与校验值 |

在对应 GitHub Actions run 的 **Artifacts** 区域下载。

## Linux 桌面试用

从可信的 main 成功构建中下载 `ohmyworkpanel-desktop-linux-x64`，将外层 ZIP 解压到空目录。在该目录执行以下命令，任一步失败就停止。

```bash
sha256sum --check SHA256SUMS &&
  tar -xzf ohmyworkpanel-desktop-linux-x64.tar.gz &&
  ./ohmyworkpanel
```

首次使用空数据目录时先创建本机管理员，再进入初始化向导。目标为兼容 Ubuntu 26.04 x86_64 的图形环境，依赖 GTK 3、WebKitGTK 4.1 和托盘运行库。此归档不能用于 AppImage 更新。CI 校验当次构建与解包后可执行文件的摘要，尚未验证桌面程序跨次编译字节一致。

## Linux Web + Server 部署

解压 `ohmyworkpanel-web-server-linux-x64.tar.gz`，进入 `ohMyWorkPanel-linux-x64`，执行：

```bash
./scripts/start.sh
```

默认监听 `0.0.0.0:8080`。隔离冒烟设置 `OHMYWORKPANEL_LOOPBACK_ONLY=1` 仅监听本机，`OHMYWORKPANEL_PORT=0` 由操作系统分配端口，`OHMYWORKPANEL_CODEX_PROXY_PORT=0` 关闭内置代理。支持以下环境变量：

- `OHMYWORKPANEL_PORT`：监听端口，默认 8080。
- `OHMYWORKPANEL_DATA_DIR`：SQLite 数据目录；默认 `$XDG_DATA_HOME/ohmyworkpanel`，未设置 XDG 时为 `$HOME/.local/share/ohmyworkpanel`。
- `OHMYWORKPANEL_WEB_DIST`：Web 静态资源目录；默认使用部署包内的 `web/`。

建议生产部署使用 systemd 等进程管理器运行，不要把 SQLite 数据目录放在部署包目录内。部署包不包含外部 Agent CLI、CLI 登录态、密钥或用户数据库。

## 当前边界

- Linux Server 目标为 x86_64 / glibc Ubuntu Runner；尚未承诺 musl、ARM64 或其他发行版 ABI 兼容。
- Windows 交付当前仅包含 Tauri NSIS Desktop 安装程序；Windows Server 产物暂不生成。
- macOS Desktop、代码签名、自动 GitHub Release、Nightly E2E 属于后续阶段。
