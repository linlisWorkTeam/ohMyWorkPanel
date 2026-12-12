---
date: 2026-12-13
topic: project-version-git
branch: codex/project-version-git
status: active
---

# 下一版本建议和 Git 关联

接续[项目群版本归属](2026-12-13-project-version-ownership.md)。后续沿用已确认的方案，将新问题和采用理由记录在[验收问答](../reference/business-baseline/decisions.md)。

- [下一版本建议](../../src-tauri/src/workflow/suggestions.rs)只接受当前项目管理员最终答复末行的 `!version {"name":"v0.2.0","reason":"集中验证离线模式"}`。需要审查时等审批通过。发布后有权限的用户可以主动采用，不能重放或自动执行。
- [Git 预览和保存](../../src-tauri/src/workflow/git_access.rs)把预览限定到账号、版本和目录。确认时重新解析 Git 并重新检查当前版本，写入或解绑使旧预览失效。旧的标签记录与已验证引用分开显示。
- [引用解析](../../src-tauri/src/workflow/git_binding.rs)使用真实的本地提交。Web 的看板、导入和预览只能通过授权 Runner。没有工作区授权时仍可使用版本管理。关联不执行 Git 写入，B20 另处理提交和远端审批。
- [Web 回归](../../scripts/ci/web-smoke.mjs)使用临时工作区和回环 ChatBot。覆盖建议、发布、重启、用户确认、重复提交和拒绝伪造预览。两套前端布局验证预览失效、复制提交号、只读历史与解除关联。
- 下一步处理 [B16 需求澄清](../reference/business-baseline/03-delivery.md#b16)，把管理员对话、可审核的路线图初稿和执行授权区分开。
## Linux 测试构建内存

[首次门禁](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49007810364/job/150739440662)在 Rust 测试程序编译时报告 LLVM 内存不足。测试子进程有 1,800,000 KiB 虚拟内存上限，旧命令默认生成完整调试信息。门禁和隔离检查统一默认使用 `CARGO_PROFILE_TEST_DEBUG=0`，保留原内存上限、调试断言、完整测试集和发布配置。需要排查符号时可在本机显式设置该变量。
