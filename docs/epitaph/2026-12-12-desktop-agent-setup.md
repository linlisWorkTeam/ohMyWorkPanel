---
date: 2026-12-12
topic: desktop-agent-setup
branch: codex/desktop-agent-setup
status: active
---

# 三条入口的门禁和桌面 Agent 设置

接续 [PR #30 的桌面启动](2026-12-12-desktop-first-run.md)。三条路径的证据与边界见[测试策略](../testing-strategy.md#desktop-first-run)、[云端自建](../reference/business-baseline/cloud-ci.md)和[受邀访问](../reference/business-baseline/invite-ci.md)。用户要求三条入口的 CI 合入后，按业务链路逐项修复。

- B01 的 [桌面向导](../../src/accounts/AgentSetup.tsx) 先复现缺少安装入口。缺失工具由用户发起安装。登录命令可复制，重新检测只核对可执行文件。安装开始后跳过不会中止安装。
- [配置事务](../../src-tauri/src/agents/desktop_setup.rs)只在桌面环境步骤开放。每个预置对象仅有一个目标成员，密钥使用现有加密接口，导入忽略文件和安装指令。不得调用会写入用户主目录的 Web 导入器。
- 本机 Windows 验收使用独立标识和临时路径的 WebView2，测了手填 ChatBot、导入 Codex、跳过及重启。没有真实安装或对外登录。默认 AppData、Linux 原生桌面及远端服务未验证。
- 后续先处理 B01/B02 的零可用成员、仅 ChatBot、有可用 CLI 三种路径、教学和默认群保护。再处理 B03 建群、B04 派发。云端首访认领和邀请有效期等未完成项见各自说明。保护默认群时需同步将原有 Mock 聊天冒烟移到独立普通群。
