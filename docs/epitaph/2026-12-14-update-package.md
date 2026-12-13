---
date: 2026-12-14
topic: update-package
branch: codex/update-package
status: active
---

# 下载与安装前复核

接续[更新来源和平台匹配](2026-12-14-update-source.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-353。只接受本次确认的下载地址与 SHA-256，临时文件失败后清理。下载与安装交接共用一个状态，避免并发重复领取。安装前的任务处理、数据备份和失败回滚仍需独立验收。
