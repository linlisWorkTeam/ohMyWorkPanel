---
date: 2026-12-13
topic: agent-git-local
branch: codex/agent-git-local
status: active
---

# 项目群中 Agent 的本地 Git 操作

接续[本地 Git 发布](2026-12-13-git-release.md)。[验收问答](../reference/business-baseline/decisions.md)第十五节说明发起权限、审查和失败处理。

- [授权与队列](../../src-tauri/src/groups/git_actions.rs)覆盖项目群管理者本人发起的普通 CLI 任务。审查生效后才受理单一的最终控制行。ChatBot、Mock、其他群的操作和未审交付均不能取得这项授权。
- [本地操作](../../src-tauri/src/workflow/git_local/agent.rs)限于状态、差异、近期日志、创建本地分支和暂存提交。分支从当前提交创建，不切换共享工作区。结果只交给对应任务的 Agent，操作列表不展示原始文件差异。面板不能收回本地 CLI 自身已有的操作系统权限。
- [队列](../../src/chat/QueuePanel.tsx)可核对操作状态。失败后由管理者处理，不能把跳过记作成功。操作须按实际桌面或 Web 环境继续，不能为绕开 Runner 在另一环境执行。
- 首次回归中，[Web 冒烟](../../scripts/ci/web-smoke.mjs)的操作列表回落到 HTML，浏览器在普通队列为空时找不到 Git 失败入口。后端临时库还捕获了只读指令接受额外参数的情况。
- Windows 本地验证使用临时应用与无远端仓库。临时编译的离线 CLI 只输出固定协议请求，面板通过真实调度器创建本地分支并将结果交回原执行者。重复请求同名分支会失败，用户通过桌面队列选择跳过。未调用外部模型。
- 限制在群根目录的 CLI 任务。每条原始需求中的每个 Agent 最多发起 5 次。原始 Git 结果单独保存于面板，仅回送给原任务。只读结果最多 16 KiB，历史操作最多展示最近 20 项。写入尚未取得确定快照或结果不明确时不能直接重试。
- Linux 首次完整门禁中 LLVM 在编译测试时触及进程虚拟地址空间上限。[门禁](../../scripts/test-gate.sh)先编译，再在原上限下运行相同的测试集，保留 Clippy、隔离与数量核对。
- Push、Merge 及完整工作区范围后续单独验收。此阶段不访问外部 Git 远端。对照 [B20](../reference/business-baseline/03-delivery.md#b20) 和 [B21](../reference/business-baseline/03-delivery.md#b21)。
