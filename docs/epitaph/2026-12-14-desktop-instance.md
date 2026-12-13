---
date: 2026-12-14
topic: desktop-instance
branch: codex/desktop-instance
status: active
---

# 桌面重复启动

接续[手机和平板工作台](2026-12-14-compact-workbench.md)。[交互测试](../testing-strategy.md#b47-桌面生命周期)。

先执行 Windows 更新助手分支。主实例持锁至退出，唤醒仅指示显示窗口，不携带参数、任务或凭据。系统窗口管理器可以拒绝抢焦。
