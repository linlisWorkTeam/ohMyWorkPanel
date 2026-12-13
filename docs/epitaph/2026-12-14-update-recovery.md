---
date: 2026-12-14
topic: update-recovery
branch: codex/update-recovery
status: active
---

# 安装失败自动回滚

接续[安装前保留程序和面板数据](2026-12-14-update-checkpoint.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-362、367。恢复只处理本次更新前记录的文件。数据库通过 SQLite 备份接口核对，避免把正常的 WAL 合并视为数据变化。内部回滚不提供用户操作入口。真实安装、系统注册表以及新版首次启动迁移失败不属于模拟安装测试。
