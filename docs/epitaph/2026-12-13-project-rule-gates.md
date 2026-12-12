---
date: 2026-12-13
topic: project-rule-gates
branch: codex/project-rule-gates
status: active
---

# 项目群规则与审查触发

接续[交付证据](2026-12-13-run-delivery-evidence.md)。[群规则参考](../reference/project-rules.md)说明权限、优先级、冲突决策和旧文件处理。

- [规则](../../src-tauri/src/groups/rules.rs)与[冲突](../../src-tauri/src/groups/rule_conflicts.rs)共用调度领取事务。命中冲突会留下队列待决事件，不创建输出。放行绑定任务与指令，修改后重新判断。旧公告写入保留结构化字段。
- [完成处理](../../src-tauri/src/groups/completion.rs)先按规则快照选择审查人，再考虑显式审查请求。自审、审查人失效转人工，排队中失效也要检查。批准前不发布后续任务。
- [旧文件](../../src-tauri/src/groups/rule_files.rs)不从磁盘导入群规则。仅停用与同工作区原公告逐字节匹配的面板文件。Web 只允许已授权的 Runner 检查。Windows 和 Linux 的链接、备份冲突和权限分别测试。
- 回环 Web 测试使用停服后的临时数据库预置独立项目及其创建者，保留系统群的权限。真实 API 走回环 ChatBot，验证没有请求越过冲突拦截。桌面浏览器覆盖两套布局、只读、失效审查人和窄屏。
- 下一步按[确认记录](../reference/business-baseline/review.md)实现驳回后的管理员决策、原上下文返工与三次上限。旧版拒绝流程暂时仍将原运行标为需要修改。
