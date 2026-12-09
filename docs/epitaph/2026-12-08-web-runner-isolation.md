---
date: 2026-12-08
topic: web-runner-isolation
status: active
---

# Web P0 安全修复

- 管理员初始化只引导缺失、锁定或仍使用旧版默认密码的管理员。已有自定义凭据保留，旧 Web 会话失效一次。
- Web 本地 CLI 使用按群批准的工作区及非 root Linux Runner。配置、可执行目录、网络和验证步骤见 [运维手册](../how-to/web-runner-isolation.md)。
- Web 文件同步复用 Runner，CI 覆盖历史管理员迁移、root 服务降权和默认断网。
- 灰度前需要为目标群配置独立工作区和 Runner UID/GID。任务取消确认、写租约和重启后副作用核验仍属于后续执行生命周期改造。
