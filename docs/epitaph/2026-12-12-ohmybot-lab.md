---
date: 2026-12-12
topic: ohmybot-lab
status: active
---

# ohMyBot 隔离管理和评测

- 第一阶段验证了跨群身份、默认 Web 设置、受限接口、原生运行与去重。第二阶段与领域知识评测之间仅完成预登记用例和模拟 JSONL 配对。
- 用户指南与接口：[ohMyBot 实验模式](../reference/ohmybot-lab.md)。范围与验收：[OpenSpec](../../openspec/changes/0005-ohmybot-eval-control/tasks.md)。
- 下一步是定位真实知识生成与授权 Codex CLI 的首个调用问题，确认可用后再跑固定任务的真实 A/B。不要把模型目录可见或本机模拟当作真实生成成功。
- 不变更生产、槽位或发布审批。对实验库持续运营和执行超时后的清理行为尚无线上验证。
