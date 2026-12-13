---
date: 2026-12-14
topic: update-checkpoint
branch: codex/update-checkpoint
status: active
---

# 安装前保留程序和面板数据

接续[更新前确认终止活动任务](2026-12-14-update-running.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-355 至 359、361、367。备份位于本机面板数据目录内，限制其他用户访问。不遍历项目目录、用户主目录或外部 CLI 配置。不提供手动备份及迁移入口。真实操作系统凭据、WebView 的本地存储和注册表未复制。可用性与失败回滚须再做安装交接测试。
