# ohMyWorkPanel

Local-first multi-agent collaboration panel: bring group chat, workspaces, and Agent tasks into one interface.

[简体中文](README.md) | **English**

[Try the interactive workbench](https://linlisworkteam.github.io/ohMyWorkPanel/#prototype) · Try `@阿码 @小验 核对报名人数` in the sample group. Check the order, send it and click “完成本步” twice. Review each item, accept the work order and confirm delivery. After starting a new version, replay v1 to the end to download the original order. Sample data stays in memory until refresh. No account or model is connected.

[![Build](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/workflows/pr-stability.yml/badge.svg)](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/workflows/pr-stability.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

## Choose a build

- [v2.2.0 stable](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.2.0) adds desktop setup, ordered mentions and task handoffs. [Build](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49313235320) · [Windows install and upgrade checks, Linux smoke tests](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49321253461).
- [v2.2.1-rc.1 preview](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.2.1-rc.1) fixes Windows workspace checks, warns before unsupported Web CLI dispatch and improves chat. The fallback timeout is 24 hours only when unset. [Build](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49548017533).
- [Workbench PR #121](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/121) was closed without merging. Its changes are outside these releases. Source instructions below follow main. [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md).

## Overview

ohMyWorkPanel provides both Web and Tauri desktop modes. Use groups to manage members, workspaces, and task execution status. Send messages in a group, or use `@member` to assign work to a configured Agent.

The project stores local application data in SQLite. Agents run through locally installed and authenticated CLI tools or the built-in Mock adapter. Built-in adapters currently include:

- Mock;
- DeepSeek Harness (`dsh`);
- Codex CLI;
- Claude Code;
- OpenCode;
- OpenClaw;
- Cursor CLI.

For complete commands, configuration, and Web API details, see the [`docs/`](docs/index.en.md). This README only provides the project entry point and the shortest path to a working setup.

## Use Cases

- Personal or small-team collaboration in a shared workspace;
- Viewing chat, Agent execution status, and task results together;
- Bringing several local Agent CLIs into one group interface;
- Using the same workflow through a browser or Tauri desktop app.

## Scope and Limitations

- This is not a hosted SaaS. It does not provide cloud Agents, cloud databases, or managed operations. Deployment, backups, and access control remain the operator's responsibility.
- The project does not install, authenticate, or purchase external Agent CLIs for you. Before using a real Agent, prepare its CLI, login session, and required credentials on the machine running ohMyWorkPanel.
- A project group's workspace path is an absolute path on the server, not a local path on the browser computer. Do not enter a client path such as `C:\...` or `/Users/...` for a remote deployment.
- Agent tasks run with the permissions of the selected CLI and operating system. Do not give an Agent an untrusted workspace, secret files, or a production directory without human review.
- The Web build is not mobile-first. A phone browser may work, but narrow screens can require horizontal scrolling.
- The project does not promise multi-node high availability, cross-node consensus, or automatic disaster recovery. Design backups, reverse proxy, TLS, and access controls separately for production.

## Quick Start

### Windows installer (recommended for end users)

Back up data and exit the previous version. Check the file against `SHA256SUMS.txt`. The Windows installer has no Authenticode signature.

If you do not want to install Node.js, Rust, or pnpm, download `ohMyWorkPanel_2.2.0_x64-setup.exe` from the [v2.2.0 Release](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.2.0) and verify it before running.

The installer includes the desktop app, frontend assets, Rust runtime dependencies, and the WebView2 offline installer. External Agent CLIs such as Codex, Claude Code, OpenCode, OpenClaw, and Cursor, along with their login credentials, are not bundled; install and authenticate them separately on the machine that executes tasks.

### Linux x64

Linux x64 requires GTK 3, WebKitGTK 4.1 and tray libraries for the desktop archive (`ohmyworkpanel-desktop-linux-x64.tar.gz`, run `./ohmyworkpanel` after extraction). For self-hosting use `ohmyworkpanel-web-server-linux-x64.tar.gz`. The web-dist archive contains static files only.

For a local trial, download the server archive and `SHA256SUMS.txt` from the same release into a new directory. The following commands verify the archive and bind the service to loopback. Open <http://127.0.0.1:8080> and follow the Web setup instructions below.

```bash
grep -F " ohmyworkpanel-web-server-linux-x64.tar.gz" SHA256SUMS.txt | sha256sum -c - &&
tar -xzf ohmyworkpanel-web-server-linux-x64.tar.gz &&
cd ohMyWorkPanel-linux-x64 &&
OHMYWORKPANEL_LOOPBACK_ONLY=1 OHMYWORKPANEL_DATA_DIR="$PWD/trial-data" bash scripts/start.sh
```

If port 8080 is busy, run `export OHMYWORKPANEL_PORT=18080` in the same terminal before starting the service. Use port 18080 in both the browser and the health check.

After a port conflict or Ctrl+C, rerun only the last line above from the extracted `ohMyWorkPanel-linux-x64` directory. Keep both environment variables to listen on loopback and reuse the same `trial-data` directory. You can skip extraction. If first-time setup is still pending, read the new code from `trial-data/web-setup-code` after the restart and keep it private.

### Prerequisites

Browser development and the Web service build require:

- Git;
- Node.js 22.23.5;
- pnpm 10.34.9.

Tauri desktop mode and the Rust server additionally require Rust 1.100.1. Windows desktop mode also requires WebView2. Install and sign in to the corresponding CLI on the machine that will run the tasks.

Without a usable CLI or ChatBot, [try the browser prototype](https://linlisworkteam.github.io/ohMyWorkPanel/#prototype). If the desktop app reports no available members (工作台暂无可用成员), select 继续配置 to [resume setup](docs/tutorials/quickstart.en.md#first-desktop-launch). A project group requires a workspace and at least one available CLI Agent.

### Option 1: Browser development preview

This is suitable for frontend development and visual preview. It only starts the Vite frontend; use the Web service or Tauri mode for login, groups, and Agents.

```bash
git clone https://github.com/linlisWorkTeam/ohMyWorkPanel.git
cd ohMyWorkPanel
pnpm install
pnpm dev
```

Open <http://127.0.0.1:1420>.

### Option 2: Complete Web service

This is the minimum complete browser setup for registration, login, groups, and messages:

A fresh database without credentials opens administrator setup. Enter the code from `web-setup-code` in the server data directory and set a strong password of at least 16 bytes for the application account `root`. Setup signs you in automatically. With an existing account or a preconfigured password file, sign in directly. See [first sign-in and password file recovery](docs/tutorials/quickstart.en.md#first-web-administrator). Local CLI execution on Web requires a [Linux Runner with per-group permissions and credentials](docs/how-to/web-runner-isolation.md) (Chinese).

```bash
git clone https://github.com/linlisWorkTeam/ohMyWorkPanel.git
cd ohMyWorkPanel
pnpm install
pnpm run build:web
cd src-tauri
OHMYWORKPANEL_LOOPBACK_ONLY=1 cargo run --no-default-features --bin ohmyworkpanel-server
```

With this setting the service listens on <http://127.0.0.1:8080> (default binding without this setting is `0.0.0.0`). Check its health endpoint:

```bash
curl http://127.0.0.1:8080/api/health
```

Expected response:

```json
{"ok":true,"service":"ohmyworkpanel"}
```

Open <http://127.0.0.1:8080> and register by invitation or sign in.

### Option 3: Tauri desktop app

```bash
git clone https://github.com/linlisWorkTeam/ohMyWorkPanel.git
cd ohMyWorkPanel
pnpm install
pnpm tauri dev
```

## Basic Usage

1. Register by invitation or sign in.
2. Create a project group with an absolute workspace path on the server, or create a chat group without a workspace.
3. Add users or Agent members.
4. Send a normal message, or use `@member name` to trigger an Agent task.
5. Follow task status and message updates; cancel or retry when appropriate.

The complete visual walkthrough is available in the [Quick Start tutorial](docs/tutorials/quickstart.en.md).

### Agent Integration

- **Mock** can [simulate replies in a Web chat group](docs/tutorials/quickstart.en.md#try-mock-on-web) without a CLI. It cannot unlock desktop onboarding or satisfy the CLI requirement for a project group.
- **Local CLI**: Desktop uses local credentials. Web requires an isolated Linux Runner with credentials configured for the group.
- **Configuration files**: use the Agent configuration feature for batch import/export. See [`docs/reference/configuration.md`](docs/reference/configuration.md) for fields and environment variables.

Never commit API keys, CLI login files, or production databases. See [`docs/reference/cli.md`](docs/reference/cli.md) for adapter parameters and known limitations.

## FAQ

### The page opens with `pnpm dev`, but login does not work. Why?

`pnpm dev` only starts the Vite frontend and does not start the Rust Web backend. Use the complete Web service option or run `pnpm tauri dev`.

### An Agent does not reply. What should I check?

Confirm that the CLI is installed on the machine running ohMyWorkPanel, authentication is complete, the selected adapter matches the CLI, and the Agent workspace exists and is accessible to the service process.

### Which workspace path should I enter for a Web deployment?

Enter an absolute path on the server filesystem. A path on the browser computer is not automatically mapped to the server.

### Where is application data stored?

Set `OHMYWORKPANEL_DATA_DIR` to choose the data directory. If unset, Windows uses `%APPDATA%\ohmyworkpanel` and Linux uses `$HOME/.local/share/ohmyworkpanel`. Back up SQLite files before changing the data directory.

### Where are the API, configuration, and deployment details?

Start at the [English documentation index](docs/index.en.md). The README does not contain the complete API, configuration tables, or internal architecture documentation.

---

## Developer Guide

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the development environment, commit conventions, and PR workflow. Common commands:

```bash
# Install dependencies and start the frontend
pnpm install
pnpm dev

# Type-check and production build
pnpm build

# Web-only build
pnpm run build:web

# Frontend unit tests
pnpm test

# Rust unit tests
cd src-tauri
cargo test --no-default-features --lib

# Rust server compile check
cargo check --no-default-features --bin ohmyworkpanel-server
```

Before opening a PR:

1. Create a topic branch from the latest default branch;
2. Submit only changes related to the issue;
3. Run relevant tests and record the commands and results in the PR description;
4. Do not commit secrets, login sessions, SQLite databases, build output, or local runtime directories;
5. Update user documentation and [`CHANGELOG.md`](CHANGELOG.md) when behavior changes.

## Reporting a problem

[Search existing issues](https://github.com/linlisWorkTeam/ohMyWorkPanel/issues) first. Specify the Pages demo, desktop or self-hosted edition. Include the version, OS or browser, minimal steps, expected outcome and actual result. Omit credentials, conversations, databases and private paths. Report vulnerabilities privately following the [security policy](SECURITY.md).

## License

This project is available under the [MIT License](LICENSE). You may use, modify, distribute, and commercially use it, provided that the copyright and license text are retained.
