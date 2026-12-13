---
date: 2026-12-14
topic: update-supervisor
branch: codex/update-supervisor
status: active
---

# Windows 更新交接

接续[安装失败自动回滚](2026-12-14-update-recovery.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-353、361、362、367。只从本次下载会话交给临时进程，不提供指定本地安装文件的命令行参数。安装过程不自动启动新版本。暂未覆盖真实 NSIS 安装、非默认安装目录及断电恢复。
