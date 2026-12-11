# 群聊回放交接

- 变更归属：[版本流水线](../version-pipeline.md)轨道 C；设计：[OpenSpec 0005](../../openspec/changes/0005-group-replay/design.md)。
- 同一 `ReplayPanel` 挂在工作台和经典壳的扩展入口，也作为独立 Vite 静态入口。聊天消息使用实时端的同一显示组件，回放里不开放实时动作。
- [导出与回放](../how-to/replay-group.md)说明了只读窗口、格式、内容边界与公开前审阅。没有部署或迁移需求，生产实例不应被重启来验证。
- `run_events` 是持久化阶段、流式片段和审阅的事实源；导出时 group snapshot 用于回放最终对账。无原始群导出时，RSI 公开演示不得标为实录。
