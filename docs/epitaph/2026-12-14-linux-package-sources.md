---
date: 2026-12-14
topic: linux-package-sources
branch: codex/linux-package-sources
status: active
---

# Linux 构建依赖来源

接续 [Windows 更新助手专项门禁](2026-12-14-windows-update-gate.md)。[配置与排查](../ci-build.md#linux-构建依赖来源)。

[向导验收首次运行](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49185603915/job/151308405109)在项目测试开始前退出。微软软件源返回 403，Ubuntu 索引请求成功。相同提交再次执行时通过了依赖安装。

将软件源选择限定在质量作业的两条 APT 命令，保持依赖清单与门禁条件不变。验收时检查缺失配置会阻断、更新失败不进入安装、两条命令的来源一致，并在 Ubuntu 作业中验证安装和后续构建。其他网络依赖仍可能失败。
