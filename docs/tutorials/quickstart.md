# Tutorial：第一次运行 ohMyWorkPanel

[简体中文](quickstart.md) | [English](quickstart.en.md)

本教程带你完成：启动服务、受邀注册或登录、进入工作区、创建群组、发送消息，以及使用 `@` 提及成员。

文中的截图来自早期版本的真实本地 Web 页面。页面文案和布局可能随版本调整；截图用于定位操作区域，不代表所有部署环境都会显示相同的群组和 Agent。

## 你将完成什么

```text
安装依赖 → 启动 Web 服务 → 登录 → 选择工作区 → 创建/进入群组 → 发送消息 → @Agent
```

如果只想确认前端能打开，可以只执行“浏览器开发预览”。如果要注册、登录、创建群组和发送消息，请执行“完整 Web 服务”。

## 1. 准备环境

浏览器开发预览和完整 Web 服务需要：

- Git；
- Node.js 22.23.5；
- pnpm 10.34.9。

完整 Web 服务还需要 Rust 1.100.1。Tauri 桌面模式另需 Tauri 对应的平台依赖；Windows 还需要 WebView2。

只想体验派工、验收和交付时，可以直接[打开交互原型](https://linlisworkteam.github.io/ohMyWorkPanel/#prototype)。它使用示例数据，无需账号、CLI 或密钥。

## 2. 启动 ohMyWorkPanel

### Windows x64 安装包

升级前备份数据并退出旧版。先对照 `SHA256SUMS.txt` 校验文件。Windows 安装包未做 Authenticode 签名。

普通 Windows 用户无需安装 Node.js、Rust 或 pnpm。打开 [v2.2.0 Release](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.2.0)，下载并在校验后运行 `ohMyWorkPanel_2.2.0_x64-setup.exe`。

该安装包包含桌面应用、前端资源、Rust 运行依赖和 WebView2 离线安装器。外部 Agent CLI 不会被打包，使用 Codex、Claude Code、OpenCode、OpenClaw 或 Cursor 前，请在执行任务的机器上单独安装并登录对应 CLI。

### Linux x64

Linux x64 桌面需要 GTK 3、WebKitGTK 4.1 和托盘运行库。解压 `ohmyworkpanel-desktop-linux-x64.tar.gz` 后运行 `./ohmyworkpanel`。自托管选 `ohmyworkpanel-web-server-linux-x64.tar.gz`，web-dist 只含静态资源。

使用预编译的 Web 服务时，可直接按[本机试用与重启步骤](../../README.md#linux-x64-桌面与服务端)操作，跳过下方的源码构建。

### 桌面首次启动

1. 在「创建本地管理员」中输入用户名、至少 16 字节的密码和确认密码。账号保存在本机。中途退出后，重启可继续未完成的设置。
2. 在「检查运行环境」中查看可用工具。检测到 CLI 不代表已经登录。按「登录指引」完成对应工具的登录后，再点「确认已登录」。只配置 ChatBot 时可以使用引导群和聊天群，创建项目群还需可用的 CLI Agent。
3. 若未配置可用的 CLI 或 ChatBot，点「跳过初始化」后会看到「工作台暂无可用成员」。点「继续配置」可回到环境检查。无需重新创建管理员。Mock 无法解锁这一步。

### 方式 A：完整 Web 服务（推荐）

此方式包含 Rust 后端、SQLite、登录、群组和 WebSocket，是本教程后续截图对应的运行方式。

首次打开网页时，请按下方的[管理员设置与登录步骤](#首次设置-web-管理员)操作。Web 本地 CLI 需[按群授权 Linux Runner 并配置凭据](../how-to/web-runner-isolation.md)。

```bash
git clone https://github.com/linlisWorkTeam/ohMyWorkPanel.git
cd ohMyWorkPanel
pnpm install
pnpm run build:web
cd src-tauri
OHMYWORKPANEL_LOOPBACK_ONLY=1 cargo run --no-default-features --bin ohmyworkpanel-server
```

上例限制服务仅监听本机（未设置时绑定 `0.0.0.0`），访问 `http://127.0.0.1:8080`。打开浏览器访问：

<http://127.0.0.1:8080>

可以在另一个终端确认服务健康状态：

```bash
curl http://127.0.0.1:8080/api/health
```

预期返回：

```json
{"ok":true,"service":"ohmyworkpanel"}
```

### 方式 B：浏览器开发预览

此方式只启动 Vite 前端，适合前端开发和页面预览，不提供 Rust API 后端。打开页面后，登录、群组和 Agent 功能可能不可用。

```bash
pnpm install
pnpm dev
```

访问 <http://127.0.0.1:1420>。

### 方式 C：Tauri 桌面模式

```bash
pnpm install
pnpm tauri dev
```

桌面模式会启动 Tauri 开发窗口。首次运行前，请确认已安装 Rust 1.100.1、Tauri 系统依赖和 Windows WebView2（Windows 环境）。

## 3. 受邀注册或登录

### 首次设置 Web 管理员

`root` 是应用内的管理员账号，无需以 Linux root 身份运行服务。通过可信连接打开 Web 地址，根据首屏选择下一步。

- **设置云端管理员**。空库且未预设凭据时，从服务端数据目录读取 `web-setup-code`（按本机试用命令启动时为 `trial-data/web-setup-code`）。输入设置码，为 `root` 设置至少 16 字节的强密码。设置成功会自动登录，设置码文件随即移除。仅在设置完成前重启时，才需重新读取该文件。
- **登录**。已有账号请用自己的密码登录。若为新库预设了密码文件，直接用 `root` 和文件中的密码登录。升级保留自定义管理员密码，旧版默认密码已停用。旧库不会重新开放首次设置，详见[管理员升级指南](../how-to/web-runner-isolation.md#管理员首次登录或从旧版升级)。

![已有账号或预设密码时的登录页](assets/quickstart-login.png)

**密码文件启动失败时**，请检查 `OHMYWORKPANEL_ADMIN_PASSWORD_FILE`。若尚未完成首次登录并打算使用密码文件，请先核对路径和服务用户的读取权限。文件应仅服务用户可读，包含至少 16 字节的强密码。首次登录确认成功后，先从启动配置移除该变量，再移走文件。如果已移走文件却仍提示“无法读取管理员密码文件”，请清除失效配置，沿用原数据目录重启。无需删除数据库。

确认登录且不再需要密码文件后，如果曾在当前终端导出该变量，请在该终端执行以下命令。赋空值仍会触发文件读取。

```bash
unset OHMYWORKPANEL_ADMIN_PASSWORD_FILE
```

### 受邀加入群组

打开管理员发来的邀请链接或输入有效邀请码。核对群名与显示名称，选择“注册后加入”或“登录后加入”。加入群组不会授予管理员权限。

## 4. 登录后认识主界面

使用管理员账号登录后，页面主要分为四个区域：

1. 左侧控制轨：切换主要页面区域；
2. 群组侧栏：查看群组、创建群组和退出登录；
3. 中间工作区：查看消息、任务状态和输入消息；
4. 右侧面板：查看成员、队列、详情和设置。

![登录后的工作区](assets/quickstart-dashboard.png)

右侧面板的“成员”页会显示当前群组中的用户和 Agent。Agent 的“待检测”状态只表示尚未完成环境检测，不代表一定可以执行任务。

## 5. 创建群组

管理员在默认工作台点击「工作空间」旁的 `＋`（创建群），打开「新建群组」。下图为旧版界面，按钮位置可能不同。

![新建群组表单](assets/quickstart-create-group.png)

按下面的顺序填写：

1. 选择群类型：
   - **项目群**：绑定工作区，可使用项目路线图和编排功能；
   - **聊天群**：不绑定工作区，适合多人和聊天机器人对话。
2. 填写群名称。
3. 填写群主名称。
4. 项目群选择已有的工作目录。聊天群跳过第 4、5 步。
5. 在项目团队中选择至少一位可用的 CLI Agent。第一位默认担任群管理员，可在创建前更换。
6. 点击“创建项目群”或“创建聊天群”。

### 工作区路径注意事项

项目群的工作目录必须满足以下条件：

- 桌面版选择当前电脑上的绝对路径。Web 版选择运行服务的主机上的绝对路径。远程访问时，浏览器所在电脑的目录对服务器可能不可见。
- 目录必须已存在，运行应用的账号需要读写权限。请按实际环境选择目录。

例如，Linux 服务器可能使用：

```text
/AI/ohMyWorkPanel
```

Windows 服务器可能使用：

```text
D:\AI\ohMyWorkPanel
```

如果只是想先测试聊天，不想准备工作区，请选择“聊天群”。

## 6. 发送第一条消息

进入群组后，在底部输入框输入消息并按 `Enter`：

```text
你好，请确认当前群组可以正常收发消息。
```

也可以点击“发送”按钮。`Shift+Enter` 用于换行，草稿会自动保存。

![发送消息后的工作区](assets/quickstart-message.png)

上图同时展示了一个真实的 Agent 失败状态：如果群组绑定的 CLI 没有安装、没有登录，或者工作区路径不可用，普通消息仍可能发送成功，但被触发的 Agent 任务会显示失败。请先检查 CLI 和工作区权限，再重试任务。

## 7. 使用 `@` 提及 Agent

在输入框输入 `@`，会出现当前群组成员列表：

![输入 @ 后的成员菜单](assets/quickstart-mention-menu.png)

操作步骤：

1. 输入 `@`；
2. 从菜单中选择要调用的 Agent；
3. 继续输入任务描述；
4. 按 `Enter` 发送。

示例：

```text
@Codex 请检查当前工作区的测试状态，并回复失败项。
```

真实 Agent 执行前，请确认对应 CLI 已安装并登录在运行服务的机器上。不同 CLI 的安装方式、认证方式和参数不同，请参考其官方文档；ohMyWorkPanel 只负责调度和展示结果。

## 8. 添加和检查 Agent

### Web 版试用 Mock

以 v2.2.0 本机 Web 服务为例。只在刚创建的普通聊天群中操作。无需真实 CLI、模型密钥或 Linux Runner。系统引导群不允许更改成员。

1. 用管理员账号按第 5 节创建聊天群。默认工作台里的「管理邀请」用于邀请用户。
2. 在同一浏览器、同一站点和端口打开兼容界面。若首页为 `http://127.0.0.1:8080/`，请打开 `http://127.0.0.1:8080/?design=legacy`。
3. 选中刚建的聊天群，在「成员 / Agent 面板」点「＋ 邀请成员」。选择 Agent，填写显示名称 `模拟助手`，适配器选择「模拟 Agent（离线演示）」，点「添加」。
4. 在兼容界面直接发送，或回到原首页并选中同一聊天群。输入 `@模拟助手 请确认报到` 并点击发送。应看到本地模拟回复。此步骤仅验证消息与任务流程。

### 接入真实 CLI

1. 先在服务器终端确认 CLI 可执行；
2. 按 CLI 官方文档完成登录或 API Key 配置；
3. 在面板中添加对应 Agent 适配器；
4. 检测 Agent；
5. 先发送只读任务，例如“列出当前目录文件”，确认执行范围正确后再执行修改任务。

## 9. 任务状态、取消和重试

发送 `@Agent` 任务后：

- 中间区域会显示任务消息和流式状态；
- 右侧“队列”页可以查看排队和运行中的任务；
- 任务失败时，先阅读错误信息，再检查 CLI 登录、可执行文件路径和工作区权限；
- 对可重试的任务使用“重试”；
- 对不应继续执行的任务使用“取消”。

不要因为界面显示 Agent 名称就默认它一定可用。可用性取决于运行服务的机器、CLI 安装状态、登录状态和工作区权限。

## 常见问题

### `pnpm dev` 能打开页面，但登录失败

这是预期行为：`pnpm dev` 只启动前端开发服务器。请改用完整 Web 服务：

```bash
pnpm run build:web
cd src-tauri
OHMYWORKPANEL_LOOPBACK_ONLY=1 cargo run --no-default-features --bin ohmyworkpanel-server
```

### 注册后看不到“新建群聊”按钮

注册用户默认不是管理员。请让管理员把你加入已有群组，或使用管理员账号创建群组。

### 创建项目群时提示“工作目录必须是服务器上的绝对路径”

请检查路径是否为运行 ohMyWorkPanel 的服务器路径、是否以根路径或盘符开头、目录是否存在，以及服务进程是否有权限访问。远程 Web 场景不要填写浏览器本机路径。

### Agent 任务显示“找不到指定的文件”

通常表示工作区不存在、服务进程看不到该路径，或 Agent 的可执行文件路径无效。先在运行服务的同一台机器上检查目录和 CLI：

```bash
# Linux/macOS
command -v codex
ls -ld /path/to/your/workspace

# Windows PowerShell
Get-Command codex
Get-Item D:\path\to\your\workspace
```

### 数据文件在哪里？

可以通过 `OHMYWORKPANEL_DATA_DIR` 指定数据目录。未设置时，Windows 默认使用 `%APPDATA%\ohmyworkpanel`，Linux 默认使用 `$HOME/.local/share/ohmyworkpanel`。修改数据目录前请备份 SQLite 文件。

## 下一步

- [文档首页](../index.md)：按 Tutorials、How-to、Explanation、Reference 浏览；
- [操作指南](../how-to/README.md)：查找具体任务的操作步骤；
- [CLI 参考](../reference/cli.md)：查看适配器和 CLI 相关说明；
- [配置参考](../reference/configuration.md)：查看环境变量和配置项；
- [路线图](../explanation/roadmap.md)：查看正式计划与 Backlog。
