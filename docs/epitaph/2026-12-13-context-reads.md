---
date: 2026-12-13
topic: context-reads
branch: codex/context-reads
status: active
---

# Agent 主动检索

接续[项目知识维护](2026-12-13-project-knowledge.md)。[用户说明](../reference/project-knowledge.md)和[验收问答](../reference/business-baseline/decisions.md)记录范围和限制。

- [权限与读取](../../src-tauri/src/groups/knowledge/lookup.rs)由真实发言身份决定，不从模型参数提取群、用户或工作目录。用户原文在当前版本内查找，跨群与执行结果仍走交接。
- [调度循环](../../src-tauri/src/scheduler/context_reads.rs)把本次查询从输出中原子移除，保留同一任务与取消令牌。上限为三次，重复和格式错误都不新增模型调用。消息详情和流式事件不得公开检索中间内容。
- [Web 回环](../../scripts/ci/context-reads.mjs)验证管理员完成维护后，另一名 Agent 发起知识、历史和零结果检索，直至最终答复后才轮到下一项。还要核对真实桌面 CLI 的明确会话恢复参数。
- 接下来检查云端管理员初始化、受邀访问和账号生命周期，沿用 [B29–B34](../reference/business-baseline/05-access.md)。
