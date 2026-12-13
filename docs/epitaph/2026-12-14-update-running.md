---
date: 2026-12-14
topic: update-running
branch: codex/update-running
status: active
---

# 更新前确认终止活动任务

接续[下载与安装前复核](2026-12-14-update-package.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-360。复用运行取消和排空机制。仅确认终止正在执行的任务，队列仍保留。确认后若执行器未按时退出，阻止安装并保留已经发生的取消记录。窗口关闭及退出策略另外验收。
