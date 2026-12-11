# 本机管理员单任务入口

`ohmyworkpanel-local-task` 供已拥有数据库与工作区文件访问权的本机管理员调用。它复用面板的 CLI adapter、上下文、原生 `task_runs`、阶段事件和完成处理。该入口使用当前用户的 CLI 登录态，不是 HTTP 服务，也不改变 Web Runner 的工作区隔离或凭据规则。

```bash
cargo build --manifest-path src-tauri/Cargo.toml --no-default-features --bin ohmyworkpanel-local-task
OHMYWORKPANEL_CODEX_NATIVE_AUTH=1 src-tauri/target/debug/ohmyworkpanel-local-task \
  --db /absolute/path/ohmyworkpanel.sqlite3 \
  --group GROUP_ID --agent MEMBER_ID --prompt-file /absolute/path/task.txt
```

数据库必须已经初始化；群和活跃 Agent 必须已存在。命令创建一条新请求及其运行，在同一事务中领取该运行后才提交，因此 Web 调度器不会抢领它。已有队列不会被此进程消费，输出中的提及和审核指令不会自动扩展为新任务；后续派发由管理员明确调用。它遵守同 Agent 串行与群并发上限，拒绝忙碌的 Agent。

凭据从当前用户 CLI 登录态或环境配置读取。Codex 使用 ChatGPT 登录时设置 `OHMYWORKPANEL_CODEX_NATIVE_AUTH=1`，不配置 API Key 代理路线。OpenCode/DeepSeek Harness 的模型和环境配置由管理员固定。调用前仅向子进程提供本任务需要的环境凭据，不把凭据写入任务文本或公开日志。

命令输出运行 ID，结束时输出状态与 final 通道文本，失败返回非零退出码。Ctrl-C 或面板取消会通知真实 CLI 停止。记录可以通过既有群状态和只读 RSI 接口查询；跨进程逐 token WebSocket 推送暂不包含在此入口内，Web 界面需刷新读取。

这是本机管理员操作能力，不授予远端群成员宿主执行权限。生产数据库、官方提交和目标硬件评测仍遵守各自审核流程。
