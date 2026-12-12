---
date: 2026-12-12
topic: desktop-first-run
branch: codex/desktop-first-run
status: active
---

# 桌面管理员及首次环境自检

## 边界与入口

接续[验收基线](2026-12-12-business-baseline.md)的 B01。用户选择新桌面空库自定义管理员账号及密码，创建后自动检测环境。再次启动无需重新登录，继续未完成的自检。旧数据库保持直接进入工作台。Web 继续独立鉴权。

- [状态及临时库测试](../../src-tauri/src/accounts/desktop.rs)复用 app_settings、原管理员和群主身份。缺少标记表示已有数据库，不能开放重设。首次标记在普通建表和种子初始化之前写入。创建身份、关联群主、更新进度须在一个事务中完成。
- [新增桌面命令](../../src-tauri/src/commands/desktop.rs)与[启动页面](../../src/accounts/DesktopStartup.tsx)在工作台挂载前处理首次设置。环境自检只读取本机 Node 和 CLI 的可执行文件信息。未读取完整配置包，也不替用户安装或登录。
- [桌面浏览器测试](../../scripts/ci/desktop-startup.mjs)使用受控的 Tauri IPC，随 Linux 打包检查执行。复测命令及 Web 边界见[测试策略](../testing-strategy.md#desktop-first-run)。

## 验证与后续

修复前复现了两条失败。未建管理员就调用 bootstrap，临时库也缺少待创建标记。修复后核对创建、重复提交、事务回滚、重启、跳过和旧库保留。

本机 Windows WebView2 验收使用独立标识和临时数据路径，验证了创建后重启继续、自检跳过后重启直达工作台。默认 AppData 写入和 Linux 原生桌面仍需另验。Web 使用本地隔离服务的临时库验证，未更新远端环境。

后续覆盖安装与登录引导、配置导入、零可用 Agent 时的限制、动态默认群和正式项目群。不要将检测到 CLI 等同于已登录或可调度。
