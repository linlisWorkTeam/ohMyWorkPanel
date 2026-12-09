---
date: 2026-12-09
topic: rsi-delivery-group
branch: feature/rsi-delivery-group
status: active
---

# RSI 交付群

内置群由稳定 ID `seed-group-ohmyworkpanel` 标识。Web 群列表和 Tauri bootstrap 只返回工作台群，交付视图的共享工作区提示也排除 RSI。按 ID 授权读取可用 `group.isRsi` 确认身份。保持原有 SQLite 记录及其授权、系统群标记和自举 Agent。客户端在首选、重连及实时事件入口兼容仍返回该群的旧服务端。

[OpenSpec 0004](../../openspec/changes/0004-rsi-delivery-group/proposal.md) 提交了待评审交付流程。实现证据账本和外部写操作前先评审 [设计决策](../../openspec/changes/0004-rsi-delivery-group/design.md#待评审决策)。

验证入口为 `pnpm run test:gate` 与 `pnpm run submit:ai`。相关测试覆盖新库、已有数据和授权、同名业务群、其他归档系统群、共享工作区、默认壳空态及重连。另用本机 Chromium 连接临时数据目录的服务器，验证两套工作台并断开服务再启动，观察到真实 WebSocket 重连后业务群仍选中且 RSI 未进入列表。

阿里云 ECS 使用独立网络命名空间、临时进程和 SQLite 数据完成 HTTP 与 API 冒烟。验证登录和静态资源、仅 RSI 时的空列表、授权读取标识、归档隐藏、同名业务群、极简自举 Agent 和共享工作区提示。验证结束后现有灰度入口仍返回 200。

现有灰度槽位 `:8081` 和生产槽位 `:8080` 由各自服务管理。生产数据位于 `/AI/ohMyWorkPanel/data`，晋升只复制产物。生产内置群可通过授权直接读取，日常工作台隐藏。

OpenCode Go 直连使用当前官方 API 路径，旧官方地址和旧默认模型在执行时兼容。每个群沿用稳定的会话标识，滚动摘要和最终回复共用该标识。自定义中转地址继续按原配置发送请求。
