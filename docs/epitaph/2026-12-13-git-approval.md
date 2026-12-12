---
date: 2026-12-13
topic: git-approval
branch: codex/git-approval
status: active
---

# 逐次批准推送和合并

接续[本地操作](2026-12-13-agent-git-local.md)。[验收问答](../reference/business-baseline/decisions.md)第十六节和[登记格式](../reference/git-operations.md)说明 B20 的用户决定和边界。

- [队列](../../src/chat/GitApproval.tsx)显示目标、操作、源提交、任务和影响。旧版本无法展示审批入口，首次前端回归和浏览器验证均复现。未收到完整预览时不能批准。
- [决策](../../src-tauri/src/groups/git_actions/approval.rs)绑定任务、发起权限、版本、快照和批准者。未执行的批准在重启后失效。尝试推送后只要结果不明，就要求人工核对。拒绝后保留记录，不接受同一任务再次发起。
- [推送仓库](../../src-tauri/src/workflow/git_local/destination.rs)按项目、工作区和桌面或 Web 分别登记。凭据只在实际执行时读取。审批不访问远端。Web Runner 需要另外授权网络。
- [执行](../../src-tauri/src/workflow/git_local/agent.rs)只支持单分支普通推送和未检出本地目标分支的快进。Windows 的测试用临时裸仓和固定 receive-pack，绕开本机 MSYS 启动失败。生产路径只接受 HTTPS。没有连接真实代码托管服务。
- 限制只作用于面板提供的 Git 操作。管理员还应限制本地 CLI 运行权限，并将登记和凭据置于工作区之外。下一步按 [B21](../reference/business-baseline/03-delivery.md#b21) 验证整个工作区的显式范围。
