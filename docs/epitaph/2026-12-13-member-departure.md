---
date: 2026-12-13
topic: member-departure
branch: codex/member-departure
status: active
---

# 移出群后的任务处置

接续[网页单会话](2026-12-13-web-session.md)。原服务在移出成员后仍保留其排队任务。[回环验收](../reference/business-baseline/invite-ci.md#移出群后的任务)在实际模型请求到达本地服务后再移除发起者，检查撤权、队列及重启结果。

移除写事务内处理当前群的等待任务，提交后再唤醒调度。保留执行中的任务和结果。接下来核对平台管理员管理账号的能力，区分群级移除、禁用和强制登出。
