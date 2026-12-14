---
date: 2026-12-14
topic: windows-wake
branch: codex/windows-wake
status: active
---

# Windows 原窗口唤醒与托盘驻留

接续[更新后的本地身份与密钥](2026-12-14-update-local-identity.md)。[交互测试](../testing-strategy.md#b47-windows-原窗口唤醒与托盘驻留)。

使用专用 Tauri 标识与 WebView2 目录，不能复用日常桌面配置。仅观察测试子进程，在隔离目录写入关闭选项，不改用户自启。系统可能限制前台焦点。

本机直接运行时在默认应用目录打开 desktop.lock 返回 Windows 错误 5。仅在临时副本改用临时数据目录后，两次真实关闭与唤醒通过。移除恢复动作后，测试检测到窗口仍隐藏。手动工作流的 windows_wake 默认关闭，仍需在 Windows 托管环境验证默认目录和系统托盘。
