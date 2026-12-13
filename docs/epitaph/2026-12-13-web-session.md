---
date: 2026-12-13
topic: web-session
branch: codex/web-session
status: active
---

# 网页单会话

接续[旧项目管理权限](2026-12-13-legacy-project-access.md)。旧版服务在相同用户第二次登录后仍允许老令牌读取群列表。复测见[登录与设备切换](../reference/business-baseline/cloud-ci.md#登录与设备切换)。

每次成功登录以新令牌替换原会话。旧版令牌首次升级时需重新登录。移出一个群仅撤销该群权限，不应退出其他群。云端、邀请及聊天回归都要使用最近一次成功登录返回的身份。

接下来核对管理员管理账号与个人自助。重置密码本身不强制退出，禁用和强制登出应关闭活动会话。
