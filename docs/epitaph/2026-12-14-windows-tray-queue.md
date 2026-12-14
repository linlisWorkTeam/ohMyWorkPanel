---
date: 2026-12-14
topic: windows-tray-queue
branch: codex/windows-tray-queue
status: active
---

# 托盘驻留中的任务队列

接续[Windows 原窗口唤醒与托盘驻留](2026-12-14-windows-wake.md)。[交互测试](../testing-strategy.md#b47-托盘驻留中的任务队列)。

仅使用临时目录和 mock 适配器。测试数据在进程停止时写入，随后通过应用启动恢复任务，关闭到托盘后只读检查运行。
