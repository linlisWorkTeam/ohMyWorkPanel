---
date: 2026-12-14
topic: linux-desktop-package
branch: codex/linux-desktop-package
status: active
---

# Linux 桌面构建产物

接续[未标记运行的中断恢复](2026-12-14-interrupted-recovery.md)。[交互测试](../testing-strategy.md#b01-linux-桌面构建产物)。

GitHub Actions 的 Linux 任务生成并验证桌面归档，不发布 Release。解压后运行 ./ohmyworkpanel。目标环境为与构建机兼容的 x86_64 Linux 图形会话，需要 GTK 3、WebKitGTK 4.1 和托盘运行库。
