---
date: 2026-12-13
topic: git-lock-lifetime
branch: codex/git-lock-lifetime
status: active
---

# Git 文件锁释放

[主线首次失败](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49093328356/attempts/1)时，已记录写入意图的推送在模拟进程退出后仍为 running。恢复会跳过正在持锁的项目。该日志没有记录当时持锁的进程或句柄。

[回归方法](../testing-strategy.md#git-操作与发布锁)保留同一文件的另一个句柄，直接覆盖释放边界。不得通过删除锁文件、绕过互斥或自动重新推送来恢复。版本发布和群内 Git 操作分别持有自己的锁。

接续[受邀注册与撤销](2026-12-13-invited-registration.md)，后续回到服务器配置与成员权限。
