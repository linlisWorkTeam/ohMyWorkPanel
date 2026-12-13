---
date: 2026-12-13
topic: project-knowledge
branch: codex/project-knowledge
status: active
---

# 项目知识维护

接续[会话复用](2026-12-13-cli-sessions.md)。[项目知识](../reference/project-knowledge.md)说明用户操作和旧数据边界。

- [邀请回归](../../scripts/ci/invite-startup.mjs)在临时数据库中模拟已有两个群的历史经验。验证加入前不可读、加入后只读本群、移除和重启后无权访问。旧直写接口对管理员也拒绝。
- [维护授权](../../src-tauri/src/groups/knowledge/authority.rs)在发起、执行、发布时校验成员、管理员、原始目标和条目版本。[回环验收](../../scripts/ci/project-knowledge.mjs)验证真实请求、持久化、修改、删除与公开回执。
- 工作区旧记忆文件保留。知识不再镜像到多个群共用的文件。Linux 隔离回归仍须检查未获授权的文件和符号链接不会被修改。
- 下一步验证普通 Agent 直接检索项目知识和长会话上下文管理。跨群请求沿用单独授权，不能把其他群的条目加入当前群提示词。
