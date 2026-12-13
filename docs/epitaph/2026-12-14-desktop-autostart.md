---
date: 2026-12-14
topic: desktop-autostart
branch: codex/desktop-instance
status: active
---

# 用户登录时启动

接续[关闭选择与后台驻留](2026-12-14-desktop-tray.md)。[交互测试](../testing-strategy.md#b47-桌面生命周期)。

Windows 使用当前用户的登录项，Linux 使用当前用户 XDG 自启目录，AppImage 优先使用原始镜像。只管理本应用可识别的内容。未实测系统注销和重登。
