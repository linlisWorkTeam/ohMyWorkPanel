---
date: 2026-12-13
topic: chatbot-context
branch: codex/chatbot-context
status: active
---

# ChatBot 工作区隔离

接续[跨群披露授权](2026-12-13-disclosure-authority.md)。调度器在构造任务上下文前按成员类型和适配器判定是否允许预读文件与检索 Wiki。保留原有 HTTP 消息窗口及已授权的交接。

在临时库验证内部提示、群规则与原始任务，使用临时文件和检索调用断言区分 CLI 与 ChatBot。具体范围见[测试策略](../testing-strategy.md#b37-chatbot-工作区隔离)。成员手动写入群消息的路径仍属于消息内容。
