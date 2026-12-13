---
date: 2026-12-13
topic: collaboration-queue
branch: codex/collaboration-queue
status: active
---

# 跨群协作的排队与重试

接续[跨群请求与授权](2026-12-13-group-collaboration.md)。[验收问答](../reference/business-baseline/decisions.md)第十九节记录等待、重试和人工处理的选择。

- [协作队列](../reference/group-collaboration.md)默认让位。需要先等答复时，保留本群普通任务的执行位。手动插队和失败待决仍沿用原规则。接收方可重新排一次优先级。
- [超时与重试](../../src-tauri/src/groups/collaboration/timing.rs)持久化在原请求上。用临时库和传入的时间验证边界。回环测试在停服时将测试库的等待时间移至过去，再启动服务核对真实的自动重试和人工接管。
- 初次回归未能读到等待方式。旧卡片缺少等待信息，翻页后没有人工操作入口。现由[管理队列](../../src/chat/CollaborationQueue.tsx)集中处理。重新请求不会重置自动重试次数。
- [后续](../reference/business-baseline/03-delivery.md#b23)按用户明确指定的群处理嵌套请求，限制跨群深度并防止循环。
