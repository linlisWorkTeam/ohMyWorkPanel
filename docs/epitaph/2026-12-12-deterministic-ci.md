---
date: 2026-12-12
topic: deterministic-ci
branch: codex/deterministic-ci
status: active
---

# 确定性 CI

轨道 E，基于 `861a1f0`。入口见 [CI 与构建产出件](../ci-build.md) 和 [测试策略](../testing-strategy.md)。

## 已实现

- [工作流](../../.github/workflows/pr-stability.yml) 保留两个受保护的检查名称。质量、Linux 和 Windows 任一未成功，汇总检查就失败。
- [门禁](../../scripts/test-gate.sh) 含故障注入和测试计数。分支基线由事件 SHA 决定，找不到显式基线直接失败。仓库 Shell 文件使用 LF，发布审批与槽位规则不变。
- 进程内单测不再临时改写 PATH、CODEX_HOME 或扩展目录。必须改变 Runner 环境的用例仅在独立进程运行。
- [浏览器冒烟](../../scripts/ci/web-smoke.mjs) 使用临时数据目录、系统分配的回环端口、无代理和随机初始密码。先做 API 往返，再重启服务验证登录、持久化和默认聊天页面。不要接入真实 CLI。
- [打包复测](../../scripts/ci/rebuild-linux.sh) 比较两个独立构建的静态包和完整包，解压验证内容和服务。Windows 校验本次安装包，NSIS 跨次哈希尚未作为门禁。

## 验证和待办

- Windows 上的隔离副本已跑通完整门禁、Chromium 登录与 Mock 回复和 NSIS 构建。故障注入使用占位二进制，只证明打包脚本能拒绝损坏的归档。
- [PR #28](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/28) 以 `296c089` 合入 main。[合并前流水线](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/48981656197) 通过 Vitest 220 项、Rust 321 项及单独执行的 3 项 Linux 隔离测试。两轮 Linux 归档摘要一致，解包冒烟及 Windows 安装包检查通过。
- 合并时 PR #26 仍独立开发。模拟合并保留了回放检查，后续更改工作流时需复核。行为变更按仓库流程先验灰度，遵守生产审批边界。
