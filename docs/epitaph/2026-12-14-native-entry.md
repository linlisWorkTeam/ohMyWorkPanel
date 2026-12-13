---
date: 2026-12-14
topic: native-entry
branch: codex/desktop-instance
status: active
---

# 原生桌面启动

接续[用户登录时启动](2026-12-14-desktop-autostart.md)。[交互测试](../testing-strategy.md#b01-原生桌面启动)。

覆盖 BR-001 至 004、012、013、391。原生测试启动真实 Tauri 进程，只操作临时数据。独立桌面会话不证明物理机托盘可见性、系统登录项或图形驱动兼容性。

[Linux 首次运行](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49169996875/job/151258330834)在建表后、角色迁移前读到旧表，报 `no such column: is_admin`。用独立连接固定复现这个窗口。只在角色列尚未创建时继续轮询，迁移后必须读到管理员，其他缺列错误直接失败。原有启动时限保持不变。
