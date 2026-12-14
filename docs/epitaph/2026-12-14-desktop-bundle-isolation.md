---
date: 2026-12-14
topic: desktop-bundle-isolation
branch: codex/desktop-bundle-isolation
status: active
---

# 桌面启动测试的构建隔离

接续[更新交接与未开放入口](2026-12-14-update-action-boundaries.md)。[交互测试](../testing-strategy.md#ci-桌面启动测试的构建隔离)。

复现过桌面跑到人工审查一节超时，随后同一目录无法再打开首次创建管理员界面。两个构建生成不同的入口文件。保留默认命令并验证后续磁盘内容替换不会改变已读取的资源。
