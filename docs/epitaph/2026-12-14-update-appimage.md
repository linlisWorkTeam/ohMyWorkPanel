---
date: 2026-12-14
topic: update-appimage
branch: codex/update-appimage
status: active
---

# Linux 便携更新

接续[Windows 更新交接](2026-12-14-update-supervisor.md)。[更新测试](../testing-strategy.md#b43-桌面更新)。

BR-353、361、362、367。使用 [AppImage 提供的路径](https://docs.appimage.org/packaging-guide/environment-variables.html) 和 [Type 2 格式标识](https://github.com/AppImage/AppImageSpec/blob/master/draft.md)。只替换已核对来源和摘要的文件，不启动下载物。新进程启动和真实挂载环境待验。
