---
date: 2026-12-14
topic: windows-tray-flows
branch: codex/windows-tray-flows
status: active
---

# 托盘中的版本编排与跨群协作

接续[托盘中的通知与执行记录](2026-12-14-windows-tray-inbox.md)。[交互测试](../testing-strategy.md#b47-托盘中的版本编排与跨群协作)。

只在 windows_wake 手动检查中运行。每个测试群使用临时目录下的独立响应程序，不调用供应商，不打开真实工作区。任务顺序不符时测试程序退出并使测试失败。
