---
date: 2026-12-13
topic: collaboration-depth
branch: codex/collaboration-depth
status: active
---

# 三层跨群协作

接续[跨群等待与重试](2026-12-13-collaboration-queue.md)。[验收问答](../reference/business-baseline/decisions.md)第二十节记录如何计算三层和逐层授权。

- [使用说明](../reference/group-collaboration.md)介绍参与群、请求范围和逐级确认。检查[协议](../../src-tauri/src/groups/collaboration/protocol.rs)时注意，单层旧记录需按第一层读取，不能因增加可选字段而使回执失效。
- [Web 协作用例](../../scripts/ci/group-collaboration.mjs)从主冒烟脚本分离，仍由原入口调用。四群使用同一个回环服务，固定住每次答复，再检查下一次发给了谁。旧服务第一次请求未返回协作层级。
- 双布局用例检查中间群的两张卡片能分别显示进度，超出三层无法展示授权摘要。仅靠前端无法判断授权，调度和存储需要再次确认每个相关群的权限及版本。
- [下一阶段](../reference/business-baseline/04-goals.md#b24)处理 Goal 自主推进、用户终验和重启恢复。
