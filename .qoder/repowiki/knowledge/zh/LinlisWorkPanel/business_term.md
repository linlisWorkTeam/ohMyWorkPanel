### ohMyWorkPanel
- 定义：项目正式名称，一个本地优先的多 Agent 协作面板，将群聊、工作区和 Agent 任务聚合在同一界面中，支持 Web 浏览器和 Tauri 桌面两种运行方式。
- 别名：LinlisWorkPanel、ohmyworkpanel

### 工作区
- 定义：Agent 执行代码任务的宿主目录，配置为服务器上的绝对路径（非浏览器所在机器的本地路径），由服务进程以自身权限访问和执行。

### 项目群
- 定义：面板中的群组概念，用于管理成员、工作区和任务执行状态；可绑定工作区，也可创建仅用于聊天的不绑定工作区的群组。
- 别名：群组

### Agent 适配器
- 定义：面板对接外部 Agent CLI 的抽象层，当前内置 Mock、Codex CLI、Claude Code、OpenCode、OpenClaw、Cursor CLI 六种实现；选择适配器即选择要调用的具体 CLI。
- 别名：适配器

### Mock 适配器
- 定义：不依赖任何外部 CLI 的测试用 Agent 适配器，用于验证界面和任务流程，无需安装或登录真实 Agent。
