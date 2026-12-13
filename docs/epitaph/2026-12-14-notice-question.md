---
date: 2026-12-14
topic: notice-question
branch: codex/notice-question
status: active
---

# Agent 提问通知

接续[版本终验通知](2026-12-14-notice-version.md)。[通知接口](../api-web.md#个人通知中心)与[验收](../testing-strategy.md#b42-个人通知中心)保持一致。

复用版本澄清会话、任务和管理员身份校验。运行切换或草稿生成后，原提问标识不能用来重新打开历史问题。

OpenCode 提供查询草案，复核时将错误的成员类型改为已定义的 user，核对当前账号、席位、任务、管理员和群范围。验收独立覆盖普通疑问句和授权失效。
