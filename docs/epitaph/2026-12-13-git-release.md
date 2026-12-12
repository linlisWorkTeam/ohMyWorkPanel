---
date: 2026-12-13
topic: git-release
branch: codex/git-release
status: active
---

# 已关联 Git 的版本发布

接续[版本移交](2026-12-13-version-transition.md)。[验收问答](../reference/business-baseline/decisions.md)第十四节记录本次范围和理由。

- BR-148 至 BR-150、BR-155 和 BR-156 覆盖 Git 关联后的本地提交、仅记录发布、失败待决和共享仓库。未明确确认过关联的旧版本不触发 Git 写入。
- [发布编排](../../src-tauri/src/workflow/git_release.rs)要求管理者和用户终验。操作绑定本人、项目、版本、报告、工作区与 Git 快照。提交前记录目标 SHA，失败可重新预览。若中断时分支是否更新尚不确定，先核对原分支。确认仓库已更新后仅补写面板结果，不自动再提交一次。
- [本地 Git](../../src-tauri/src/workflow/git_local.rs)只提交已暂存变更，不推送，不自动收集其他文件。共享目录可能含其他群已暂存的工作，用户须先查看预览。Web 依赖 Linux Runner 授权，不回退到宿主执行。未授权仍可选择仅记录发布。
- 首次回归时，同一绑定版本在终验后仍能通过旧发布接口直接返回 HTTP 200。现在[Web 回归](../../scripts/ci/web-smoke.mjs)验证拒绝旧入口、未授权 Runner、伪造和重复确认，以及显式仅记录后的重启读取。[浏览器回归](../../scripts/ci/desktop-startup.mjs)检查两套布局。
- Windows 原生桌面使用独立配置、临时数据库和无远端的临时仓库。用回环服务模拟预验收，用户通过终验并确认提交。校验新提交只有暂存快照，后续修改与未跟踪文件都留在工作区。
- 每个发生本地发布操作的版本在数据库旁保留一个空锁文件。锁由操作系统释放，文件名使用版本 ID 摘要。共享目录的其他群不受该锁阻塞。预览最多 256 条暂存路径和 1 MiB 原始差异元数据。构建提交时最多 128 个变更目录和 32 MiB 原目录元数据，超限拒绝，不截断提交。
- 硬链接回归发现本地 Git 引用日志可能与工作区文件共用内容。写入前检查日志链接数，拒绝会修改其他文件的情况。分支更新前再次检查操作账号、群、版本和终验。
- 下一步处理 Agent Git 操作、Push 与 Merge 的独立审批，见 [B20](../reference/business-baseline/03-delivery.md#b20)。仓库已有的开发者发布流程仍按[发版清单](../release-checklist.md)执行。
