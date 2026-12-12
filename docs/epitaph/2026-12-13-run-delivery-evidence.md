---
date: 2026-12-13
topic: run-delivery-evidence
branch: codex/run-delivery-evidence
status: active
---

# 单次交付证据

接续[运行控制](2026-12-13-project-run-controls.md)。本轮处理 [B11](../reference/business-baseline/02-queue.md#b11) 的结果展示、来源和重试隔离。[查询接口与自报格式](../reference/run-delivery.md)列出可用字段。

- [适配器](../../src-tauri/src/agents/adapters/evidence.rs)在过滤空文本前读取支持的元数据。Codex 文件变化来自已完成的结构化事件。仅有普通输出、工具命令、共享 Git 变更或文件时间时不做推断。历史摘要请求不计入正文用量。
- [交付记录](../../src-tauri/src/groups/delivery.rs)将适配器信息与 Agent 自报分开写入运行事件。自报与成功完成同事务。按群、执行者、运行和输出消息核对来源。重启后中断的任务缺少准确结束时间，耗时留空。
- [结果卡片](../../src/chat/RunDelivery.tsx)按需查询，按群与任务隔离响应。权限沿用运行所属群和桌面可见性检查。两套布局均提供入口。
- 临时库回归覆盖同一工作区双群、重试、无效上报、回滚和重启。Web 冒烟由回环服务返回模拟用量及自报结果，分别核对 API、页面和重启后的持久化。不衡量外部模型能否按约定自报。
- 下一阶段处理自动审查、原上下文返工、群规则与冲突决策。用户已在[补充确认](../reference/business-baseline/review.md)确定具体边界。
