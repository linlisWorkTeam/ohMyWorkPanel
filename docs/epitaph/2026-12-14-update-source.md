---
date: 2026-12-14
topic: update-source
branch: codex/update-source
status: active
---

# 更新来源和平台匹配

接续[桌面更新发现与拒绝](2026-12-14-update-discovery.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-352、353。v2.1.2 的 GitHub 正式发布包含 Windows x64 安装包及摘要文件，没有 Linux 桌面包。只匹配指定平台的正式包，不猜测替代下载地址。保留显式指定清单。真实发布源可用性与安装器执行不进入 CI。
