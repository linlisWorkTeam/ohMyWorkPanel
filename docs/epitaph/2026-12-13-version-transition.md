---
date: 2026-12-13
topic: version-transition
branch: codex/version-transition
status: active
---

# 发布后待发送需求与版本移交

接续[逐轮执行和版本验收](2026-12-13-wave-acceptance.md)。[验收问答](../reference/business-baseline/decisions.md)第十三节记录 B19 的选择和理由。

- 原消息入口仍拒绝没有活动版本的执行请求。发起人可选择[暂存](../../src-tauri/src/groups/waiting.rs)，不生成正式消息和任务。切换账号、切群、离群或代发时不能访问他人待发内容。
- 新建、导入或采用建议后，由原发起人确认目标版本。发送复用[原群派发事务](../../src-tauri/src/groups/dispatch.rs)，检查原引用和有序提及。成功后才通知客户端和调度器，存储失败保留待发记录。接口见 [Web 索引](../api-web.md)。
- [版本移交](../../src-tauri/src/workflow/inheritance.rs)固定最近正式发布的同群版本，以可核对的结构化内容为依据。共享目录不授权跨群，不用普通聊天补齐缺项。最多保留 64 条有效交接。管理员规划和澄清时每类最多注入 6 项，每项最多 160 字，并隔离旧会话和工作区经验。
- [服务端回归](../../scripts/ci/web-smoke.mjs)贯穿原版本发布、本人暂存、重启、采用建议、确认版本和重复发送。首次回归时待发入口返回 HTTP 405。
- 同一浏览器的 Web 草稿按账号和群区分，无法确认归属的旧缓存不再自动恢复。应用内私有待发使用现有 SQLite 设置存储，不能替代对本机数据文件的访问控制。
- [Git 联动和用户审批](../reference/business-baseline/03-delivery.md#b20)在 B20 单独处理。此阶段未执行项目仓库的提交或推送。
