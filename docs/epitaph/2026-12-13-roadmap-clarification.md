---
date: 2026-12-13
topic: roadmap-clarification
branch: codex/roadmap-clarification
status: active
---

# 需求澄清和路线图审批

接续[版本建议与 Git 关联](2026-12-13-project-version-git.md)。[验收问答](../reference/business-baseline/decisions.md)第十节记录了 B16 的选择和理由。

- [澄清会话](../../src-tauri/src/workflow/ask.rs)在派发时绑定版本、发起人、管理员和当轮状态。平台管理员可代发普通消息，不能借代发进入他人澄清。受审回复等待通过，取消、换人和已失效的初稿不能覆盖人工编辑。
- 最终正文最后一行可写 `!ask {"question":"支持哪些平台？"}` 或 `!roadmap {"what":"离线启动","who":"桌面组","how":"本地缓存","oneLiner":"离线可用"}`。字段要求非空单行。问句和一句话至多 512 字，其余字段各至多 2000 字。混入委派等控制动作会失效。
- [路线图编辑器](../../src/workflow/RoadmapEditor.tsx)独立展示初稿，明确载入或保留原文再保存。未保存的表单只在当前登录会话的窗口内按群和版本保留。[审批](../../src-tauri/src/workflow/approval.rs)校验后才允许启动，后续编辑保留执行进度。旧版已有 Wave 的明确审批状态继续有效。
- [Web 回归](../../scripts/ci/web-smoke.mjs)用本地回环服务核对重启后实际请求。曾复现空路线图可审批、澄清发起人缺失及 ChatBot 按群聊格式解析而丢弃问答。现把限定范围的澄清历史整体交给模型，不从用户文本推断发言角色。
- 下一步按 [B17](../reference/business-baseline/03-delivery.md#b17)处理执行中按轮规划、串行分配和管理员验收。B16 尚未改变默认 Wave 拆分和发布流程。
