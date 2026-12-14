---
date: 2026-12-14
topic: windows-tray-goal
branch: codex/windows-tray-goal
status: active
---

# 托盘中的目标自动推进

接续[托盘驻留中的任务队列](2026-12-14-windows-tray-queue.md)。[交互测试](../testing-strategy.md#b47-托盘中的目标自动推进)。

使用仅在本机回环地址监听的测试 WebView2。仅向测试群发起目标，检查运行的自动派发标记、回复和轮次。不得在日常用户的 WebView2 开启测试端口。

模拟成员不返回目标判决。运行完成后，系统应记录无进展并暂停。确认继续使用 start_goal，approve_goal 只用于逐轮审批。确认恢复到活动状态后才重新启动应用，检查再次暂停且没有重复派发。
