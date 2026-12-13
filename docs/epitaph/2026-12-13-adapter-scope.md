---
date: 2026-12-13
topic: adapter-scope
branch: codex/adapter-scope
status: active
---

# Agent 接入范围

接续[成员原生 CLI 限制](2026-12-13-cli-permissions.md)。旧版接受远程配置，且本地清单能增加或替换适配器。按 B36 关闭这些接入方式，原有记录仍然保留。服务不再查询或取消旧远端任务，不能据本地任务状态推断远端操作是否完成。测试入口见[接入边界验收](../reference/business-baseline/invite-ci.md#agent-接入范围)。

继续核对模型选择、不可用成员派发及 ChatBot 职责边界。
