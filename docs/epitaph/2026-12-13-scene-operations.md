---
date: 2026-12-13
topic: scene-operations
branch: codex/scene-operations
status: active
---

# 场景任务操作

接续[共享场景布置](2026-12-13-scene-room.md)。[场景任务](../../src/scene/SceneDesk.tsx)按所选成员打开，复用群消息、资料与运行控制。切换群时卸载旧弹窗，草稿留在原场景期间，离开即丢弃。拖放只改变收件成员，确认后才会进入群聊。

[浏览器验收](../../scripts/ci/scene-dispatch.mjs)核对真实离线运行和群切换。后续成员历史和 Token 统计需覆盖群快照以外的旧任务，不能把缺失值累计为零。
