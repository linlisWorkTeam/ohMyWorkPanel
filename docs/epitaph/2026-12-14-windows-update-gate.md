---
date: 2026-12-14
topic: windows-update-gate
branch: codex/windows-update-gate
status: active
---

# Windows 更新助手专项门禁

接续[桌面启动测试的构建隔离](2026-12-14-desktop-bundle-isolation.md)。[交互测试](../testing-strategy.md#b43-windows-更新助手专项门禁)。

保持现有必需检查名称。Windows 更新助手专项属于 B43 的业务回归，和独立的旁路报告实验无关。

[Windows 原生专项](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49202880095/job/151369370116)已完成两次唤醒和六条后台回复，随后未找到端口文件。改为每次应用启动使用独立目录，队列阶段显式传入回环端口和本次应用标识。见[托盘中的目标自动推进](../testing-strategy.md#b47-托盘中的目标自动推进)。

[显式端口复验](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49207431891/job/151383896869)在托管机器被拒绝。最终沿用 Linux 的临时构建方式，将验收脚本限定在测试程序中。每一阶段须先收到对应的页面回执，同时从进程外验证窗口状态与数据库结果。
