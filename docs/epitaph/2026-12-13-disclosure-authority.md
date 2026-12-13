---
date: 2026-12-13
topic: disclosure-authority
branch: codex/disclosure-authority
status: active
---

# 跨群披露授权

接续[项目管理身份](2026-12-13-manager-identity.md)。聊天群默认响应者可以提问，只有有效的管理员 Agent 可以批准[跨群协作](../reference/group-collaboration.md)。在授权快照、解析目标和逐跳复核时检查身份。对失效的旧请求也不传递摘要。

[Web 验收](../../scripts/ci/group-collaboration.mjs)用临时数据库和测试专用回环接口验证。普通对话和发起方用 ChatBot，接收方用独立 Agent。后续关注工作区内容注入。
