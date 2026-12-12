---
date: 2026-12-13
topic: workspace-snapshot
branch: codex/workspace-snapshot
status: active
---

# 共享工作区快照

接续[推送和合并审批](2026-12-13-git-approval.md)。[验收问答](../reference/business-baseline/decisions.md)第十七节记录 B21 的提交范围和引用选择。

- [版本发布](../../src-tauri/src/workflow/git_release.rs)增加显式选择的整个工作区模式。默认暂存提交和仅记录模式继续有效。Agent 直接提交仍限暂存范围。
- [快照](../../src-tauri/src/workflow/git_local/workspace.rs)要保留原 HEAD、工作目录和索引。单独保留版本引用，重启只核对原引用和预期提交号，不重新写入。参阅 [Git 操作](../reference/git-operations.md)。
- 首次回归中，[界面](../../src/workflow/VersionGitRelease.tsx)缺少工作区选项，后端不识别该模式，Web 普通成员甚至在权限校验前收到 400。回归分别覆盖受控浏览器、临时仓库、真实 Web 入口和重启恢复。
- 旧版真实 Windows 应用能进入发布预览，选择快照时找不到选项。额外回归确认空仓没有真实索引也能预览。显式配置外部排除文件时原先会误纳入已忽略的文件，现停止并提示。
- 共享目录只影响工作区内容。跨群对话、记忆和版本上下文应由后续 [A2A 业务请求](../reference/business-baseline/03-delivery.md#b22)单独授权。

## Linux 隔离回归

首次 PR 验证在非 root 的 Runner 快照用例返回 101。原脚本在保存测试输出前因错误退出。保留失败输出与原退出码，继续要求精确命中且只有一条成功记录。

Web 的 Git 元数据根通过已打开的目录句柄定位。发布引用时，检查句柄下的引用和日志各层路径，拒绝仓库中出现的链接。桌面端仍检查元数据根本身。
