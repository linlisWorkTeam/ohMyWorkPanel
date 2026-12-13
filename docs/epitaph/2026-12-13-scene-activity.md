---
date: 2026-12-13
topic: scene-activity
branch: codex/scene-activity
status: active
---

# 场景中的执行状态

接续[ChatBot 工作区隔离](2026-12-13-chatbot-context.md)。两套场景共用[执行状态](../../src/scene/activity.ts)。待用户处理的失败或暂停优先于排队项，工作中的成员插队完成后仍可显示先前的待决状态。

[验收脚本](../../scripts/ci/desktop-startup.mjs)核对执行和暂停后重新进入场景，返回聊天继续完成原有运行控制。独立成员和队列组合见[投影测试](../../src/scene/activity.test.ts)。后续接入协作关系、角色外观和场景内操作。
