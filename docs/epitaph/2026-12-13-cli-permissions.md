---
date: 2026-12-13
topic: cli-permissions
branch: codex/cli-permissions
status: active
---

# 成员原生 CLI 限制

接续[面板工具权限](2026-12-13-panel-tools.md)。两套权限分别生效，原生限制按成员保存，配置变化时重新开始会话。更换工具不得默默解除限制。测试覆盖范围见[原生限制验收](../reference/business-baseline/invite-ci.md#成员原生-cli-限制)。

受控子进程检查命令参数和失败分支。工具本身如何执行参数取决于安装版本，管理员仍需独立管理主机隔离和面板授权。
