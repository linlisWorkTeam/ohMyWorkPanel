# Tutorial: Run ohMyWorkPanel for the First Time

[简体中文](quickstart.md) | **English**

This tutorial walks through starting the service, registering by invitation or signing in, entering a workspace, creating a group, sending a message, and mentioning a member with `@`.

The screenshots come from real local Web pages running an earlier version. Labels and layout may change between releases; use the screenshots to locate controls, not as a guarantee that every deployment has the same groups or Agents.

## What You Will Complete

```text
Install dependencies → Start the Web service → Sign in → Choose a workspace → Create or enter a group → Send a message → @Agent
```

If you only want to confirm that the frontend opens, use the browser preview. To register by invitation, sign in, create groups, and send messages, use the complete Web service.

## 1. Prepare the Environment

Browser preview and the complete Web service require:

- Git;
- Node.js 22.23.5;
- pnpm 10.34.9.

The complete Web service also requires Rust 1.100.1. Tauri desktop mode requires the platform dependencies for Tauri; Windows also requires WebView2.

[Try the browser prototype](https://linlisworkteam.github.io/ohMyWorkPanel/#prototype) to assign, review and deliver sample work without an account, CLI or API key.

## 2. Start ohMyWorkPanel

### Windows x64 installer

Back up data and exit the previous version. Check the file against `SHA256SUMS.txt`. The Windows installer has no Authenticode signature.

Windows users do not need to install Node.js, Rust, or pnpm. Open the [v2.2.0 Release](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.2.0), download `ohMyWorkPanel_2.2.0_x64-setup.exe`, and verify it before running.

The installer includes the desktop app, frontend assets, Rust runtime dependencies, and the WebView2 offline installer. External Agent CLIs are not bundled. Install and authenticate Codex, Claude Code, OpenCode, OpenClaw, or Cursor separately on the machine that executes tasks.

### Linux x64

Linux x64 requires GTK 3, WebKitGTK 4.1 and tray libraries for the desktop archive (`ohmyworkpanel-desktop-linux-x64.tar.gz`, run `./ohmyworkpanel` after extraction). For self-hosting use `ohmyworkpanel-web-server-linux-x64.tar.gz`. The web-dist archive contains static files only.

For the prebuilt Web service, follow the [local trial and restart steps](../../README.en.md#linux-x64) and skip the source build below.

### First desktop launch

1. On 创建本地管理员, enter a username and a password of at least 16 bytes, then confirm it. The account stays on this computer. Restarting the app resumes unfinished setup.
2. Review available tools under 检查运行环境. Detecting a CLI does not verify sign-in. Follow 登录指引 to sign in to your tool before selecting 确认已登录. A configured ChatBot alone gives access to the guide and chat groups. Project groups also require an available CLI Agent.
3. If you skip setup (跳过初始化) without a usable CLI or ChatBot, the app reports no available members (工作台暂无可用成员). Select 继续配置 to return to the environment check. Keep your existing administrator account. Mock cannot unlock this step.

### Option A: Complete Web service (recommended)

This option includes the Rust backend, SQLite, authentication, groups, and WebSocket. It is the mode used for the screenshots in the rest of this tutorial.

When you first open the page, follow the [administrator setup and sign-in steps](#first-web-administrator) below. Local CLI execution on Web requires a [Linux Runner with per-group permissions and credentials](../how-to/web-runner-isolation.md) (Chinese).

```bash
git clone https://github.com/linlisWorkTeam/ohMyWorkPanel.git
cd ohMyWorkPanel
pnpm install
pnpm run build:web
cd src-tauri
OHMYWORKPANEL_LOOPBACK_ONLY=1 cargo run --no-default-features --bin ohmyworkpanel-server
```

With this setting the service listens on `http://127.0.0.1:8080` (otherwise it binds to `0.0.0.0`). Open:

<http://127.0.0.1:8080>

Check the service from another terminal:

```bash
curl http://127.0.0.1:8080/api/health
```

Expected response:

```json
{"ok":true,"service":"ohmyworkpanel"}
```

### Option B: Browser development preview

This option starts only Vite. It is useful for frontend development and page preview, but it does not provide the Rust API backend. Login, groups, and Agent features may not work.

```bash
pnpm install
pnpm dev
```

Open <http://127.0.0.1:1420>.

### Option C: Tauri desktop mode

```bash
pnpm install
pnpm tauri dev
```

The command opens a Tauri development window. Before the first run, install Rust 1.100.1, the Tauri system dependencies, and WebView2 on Windows.

## 3. Register or Sign In

### First Web administrator

`root` is the application administrator. The service does not need Linux root privileges. Open the Web address over a trusted connection and follow the screen you see.

- **Administrator setup** appears for a fresh database without credentials. Read `web-setup-code` in the server data directory (`trial-data/web-setup-code` for the local trial). Enter the code and set a strong password of at least 16 bytes for `root`. Setup signs you in automatically and removes the code file. Read a new code only if you restart before finishing setup.
- **Sign in** with your existing password. If you supplied a password file for a fresh database, use `root` and the password from the file. Upgrades preserve custom administrator passwords and disable the old default password. Existing databases do not reopen setup. See the [administrator upgrade guide](../how-to/web-runner-isolation.md#管理员首次登录或从旧版升级) (Chinese).

![Sign-in screen for an existing account or a preset password](assets/quickstart-login.png)

**If the service cannot read the password file**, check `OHMYWORKPANEL_ADMIN_PASSWORD_FILE`. For unattended setup, check the file path and permissions first. Only the service user should be able to read the file. Use a strong password of at least 16 bytes. Once you confirm sign-in, remove the setting from the launch configuration before moving the file. If you moved the file first, remove the stale setting and restart with the same data directory. Keep the database intact.

Once you have signed in and no longer need the file, run this command in the shell where you exported the variable. An empty value still triggers a file read.

```bash
unset OHMYWORKPANEL_ADMIN_PASSWORD_FILE
```

### Join by invitation

Open an invitation link or enter a valid code from the administrator. Check the group and display name. Register to join or sign in with an existing account. Joining a group does not grant administrator privileges.

## 4. Understand the Main Interface

After signing in as an administrator, the page has four main areas:

1. Left control rail: switch between major page areas;
2. Group sidebar: view groups, create groups, and sign out;
3. Center workspace: view messages, task status, and compose messages;
4. Right panel: view members, queue, details, and settings.

![Signed-in workspace](assets/quickstart-dashboard.png)

The Members tab on the right shows users and Agents in the current group. An Agent marked “Not checked” has not completed the environment check; this does not guarantee that it can execute tasks.

## 5. Create a Group

As an administrator, click `＋` (创建群) next to 工作空间 in the default workspace. The screenshot shows an older layout.

![New group form](assets/quickstart-create-group.png)

Fill it in as follows:

1. Choose a group type:
   - **Project group**: binds a workspace and enables project roadmap and orchestration features;
   - **Chat group**: has no workspace and is suitable for people and chatbots.
2. Enter a group name.
3. Enter the group owner name.
4. Choose an existing workspace directory for a project group. Skip steps 4 and 5 for a chat group.
5. Select at least one available CLI Agent for the project team. The first selection becomes the group administrator by default. You can change it before creating the group.
6. Click “Create project group” or “Create chat group”.

### Workspace path rules

Choose an absolute path on the local computer for desktop or on the server for Web. A remote server may have no access to files on your browser computer. The directory must already exist and the application account needs read and write access.

For example, a Linux server may use:

```text
/AI/ohMyWorkPanel
```

A Windows server may use:

```text
D:\AI\ohMyWorkPanel
```

Choose a chat group if you want to test messaging without preparing a workspace.

## 6. Send the First Message

Enter a message in the bottom composer and press `Enter`:

```text
Hello. Please confirm that this group can send and receive messages.
```

You can also click the Send button. Use `Shift+Enter` for a new line; drafts are saved automatically.

![Workspace after sending a message](assets/quickstart-message.png)

The screenshot also shows a real Agent failure state. If the group's CLI is not installed, not authenticated, or the workspace is unavailable, the ordinary message can still be sent while the triggered Agent task fails. Check the CLI and workspace permissions before retrying.

## 7. Mention an Agent with `@`

Type `@` in the composer to open the current group member list:

![Member menu after typing @](assets/quickstart-mention-menu.png)

1. Type `@`;
2. Select the Agent from the menu;
3. Continue typing the task;
4. Press `Enter` to send.

Example:

```text
@Codex Check the current workspace test status and report failures.
```

Before running a real Agent, confirm that its CLI is installed and authenticated on the machine running the service. Installation, authentication, and parameters differ by CLI; ohMyWorkPanel schedules the task and displays its result.

## 8. Add and Check an Agent

### Try Mock on Web

This walkthrough uses the local v2.2.0 Web service and a fresh chat group. It requires no CLI, model key or Linux Runner. The system guide group has a fixed membership.

1. As an administrator, create a chat group as shown in section 5. The default workspace uses 管理邀请 for user invitations.
2. Open the compatibility view in the same browser, on the same host and port. If your home page is `http://127.0.0.1:8080/`, visit `http://127.0.0.1:8080/?design=legacy`.
3. Select the new chat group. In 成员 / Agent 面板, choose ＋ 邀请成员. Select Agent, enter `模拟助手` as the display name, select 模拟 Agent（离线演示） as the adapter, then click 添加.
4. Stay in the compatibility view or return to the original home page and select the same chat group. Send `@模拟助手 请确认报到`. Expect a local simulated reply. This checks the message and task flow only.

### Connect a real CLI

1. Confirm that the CLI is executable on the server;
2. Complete its login or API-key setup according to the CLI's official documentation;
3. Add the matching Agent adapter in the panel;
4. Run the Agent check;
5. Start with a read-only task, such as listing the current directory, before allowing changes.

## 9. Task Status, Cancel, and Retry

After sending an `@Agent` task:

- the center area shows the task message and streaming status;
- the Queue tab on the right shows queued and running tasks;
- when a task fails, read the error and check CLI login, executable path, and workspace permissions;
- use Retry for tasks that are safe to run again;
- use Cancel when the task should not continue.

Do not assume that an Agent is usable just because its name is visible. Availability depends on the server, CLI installation, login state, and workspace permissions.

## FAQ

### `pnpm dev` opens the page, but login fails

This is expected: `pnpm dev` starts only the frontend development server. Use the complete Web service:

```bash
pnpm run build:web
cd src-tauri
OHMYWORKPANEL_LOOPBACK_ONLY=1 cargo run --no-default-features --bin ohmyworkpanel-server
```

### The “Create group” button is missing after registration

Registered users are not administrators by default. Ask an administrator to add you to an existing group, or use an administrator account to create one.

### Creating a project group says the workspace must be an absolute server path

Check that the path belongs to the server running ohMyWorkPanel, starts with a root or drive prefix, already exists, and is accessible to the service process. In a remote Web deployment, do not enter a path from the browser computer.

### An Agent task says that a file or path cannot be found

The workspace may not exist, the service process may not be able to see it, or the Agent executable may be unavailable. Check both on the machine running the service:

```bash
# Linux/macOS
command -v codex
ls -ld /path/to/your/workspace

# Windows PowerShell
Get-Command codex
Get-Item D:\path\to\your\workspace
```

### Where is the data stored?

Set `OHMYWORKPANEL_DATA_DIR` to choose the data directory. If unset, Windows uses `%APPDATA%\ohmyworkpanel` and Linux uses `$HOME/.local/share/ohmyworkpanel`. Back up SQLite files before changing it.

## Next Steps

- [Documentation index](../index.en.md): browse Tutorials, How-to, Explanation, and Reference;
- [How-to guides](../how-to/README.en.md): follow task-oriented instructions;
- [CLI reference](../reference/cli.md): read adapter and CLI details;
- [Configuration reference](../reference/configuration.md): read environment variables and configuration fields;
- [Roadmap](../explanation/roadmap.md): see formal plans and the Backlog.
