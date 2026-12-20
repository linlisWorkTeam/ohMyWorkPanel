---
date: 2026-08-05
topic: version-pipeline
status: active
---

# ohMyWorkPanel 版本流水线（发展方向锁定）

> **本文是产品/平台演进的单一事实源（SSOT）。**  
> 新功能先在本文件占位（轨道 + 阶段），再开 Feature / 写 epitaph；禁止「东改西改」无版本归属的散弹改动。  
> 细节仍以 `docs/epitaph/*` 与 `docs/superpowers/{specs,plans}/*` 为准；本文件只看**流水线与方向**。  
> 上一正式版为 [v2.1.2](https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/tag/v2.1.2)。新版本按独立标签交付，保留原安装包和记录。

## 轨道 E · Goal 执行环境

非 Linux 网页在启动和实际派单前检查本地 CLI 可用性。桌面仍需本机确认，网页不得切换成本机权限。

## 轨道 E · 2.2.x 前端体验验收（本机隔离灰度已验）

统一工作台的导航、阅读、状态和监控界面。用合成群验收桌面、窄屏、触控、键盘与浅深主题，留存视觉差异、业务操作证据和独立评审记录。确定性检查与主观评审分开报告，不改调度、接口、数据或生产环境。详见[本轮验收与交接](epitaph/2026-12-18-workbench-ux.md)。

## 轨道 E · 工作台阅读与状态

用合成对话核对同刻派单顺序、失败审阅、长文、文件引用及窄屏成员状态。只改展示，不回写历史。

## 轨道 E · Windows 成员工作区

默认成员目录保存后应能再次加载。普通绝对路径、相对路径与规范化路径应指向同一群内目录，拒绝相邻群目录。

## 轨道 E · v2.2.1-rc.1 长任务修复

仅对缺失任务超时设置的环境提供一天默认值，保留旧库和适配器显式值。仅发布候选版。

## 轨道 E · v2.2.0 发布

v2.2.0-rc.1 已发布，[安装和升级验收](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49305000175)通过。正式版使用独立构建，需另验 RC 升级、旧版升级和新安装，通过后才标为最新正式版。详见[发布验收](how-to/release-2.2.md)。

## 怎么用（Agent / 人类）

1. 动手前：确认改动属于哪条**轨道**、落在哪个**阶段**（已交付 / 进行中 / 下一站）。
2. 不在流水线上的需求：先讨论是否立项，写入「下一站」或「暂缓」，再实现。
3. 发版：灰度 `:8081` → docs → commit →（管理员批）promote `:8080`。嵌套调用 ≤3。
4. 版本号说明：历史 epitaph 用过平台小步 `v1.2`…`v1.7` 与 `BaseV1.0.0`。Git tag 与 `package.json` 对齐产品里程碑（`v1.1.0` / `v1.2.0` / `v1.3.0` / **`v2.0.0`**）。**勿把历史 epitaph「v1.3 双槽位」当成 tag `v1.3.0`。**

---

## 流水线总览（左→右）

```text
[地基 v0.x] → [协作内核 v1.2–v1.7] → [Base V1.0.0 生产基线]
                                              │
                    ┌─────────────────────────┼─────────────────────────┐
                    ▼                         ▼                         ▼
            [轨道 A 工作群]            [轨道 B 发布与稳态]          [轨道 C 扩展 Live]
                    │                         │                         │
                    ▼                         ▼                         ▼
            [轨道 D 聊天群] ← 方向已议，Phase1 待拍板
                    │
                    ▼
            [轨道 E 质量与测试债务]
```

---

## 已交付流水线（按时间 / 里程碑）

### 阶段 0 — 地基（v0.1–v0.4）

| 里程碑 | 能力摘要 | 交接 |
|---|---|---|
| v0.1 MVP | 群 CRUD、@ 触发、调度排队/取消/重试、mock / Codex / Claude | `docs/roadmap.md` 早期条目 |
| v0.2 | OpenCode / Cursor 适配器、AGENTS、smoke | 同上 |
| v0.3–v0.4 | OCR、Windows 路径、Tauri+Web 双模等 | epitaph archive v0.4 |

### 阶段 1 — 协作内核（v1.0–v1.7，Base 前）

| 里程碑 | 能力摘要 | 交接 |
|---|---|---|
| v1.0–v1.1 | PM：Roadmap / Feature / Task API + 前端面板 | `epitaph/2026-07-19-v1.0-pm-frontend.md` |
| v1.2 | Experience / Logs 面板；Web 服务可启动 | `epitaph/2026-08-01-v1.2-experience-logs-startup.md` |
| v1.3 | **生产/灰度双槽位**；freeze / deploy-canary / promote；数据隔离 | `epitaph/2026-08-01-v1.3-prod-canary.md` |
| v1.4 | 流式 parts；**同 Agent 串行**；Cursor session resume | `epitaph/2026-08-01-v1.4-streaming-session.md` |
| v1.5 | 测试策略 + **canary 前门禁** `test:gate` | `epitaph/2026-08-03-v1.5-test-gate.md` |
| v1.6 | 服务端路径/mkdir；群公告；项目工作流视图；Ops API | `epitaph/2026-08-03-v1.6-workflow-pm.md` |
| v1.7 | run phases；chatbot；workspace 沙箱；keep-alive；内存门禁约束 | `epitaph/2026-08-03-v1.7-chatbot-phases.md` |

### 阶段 2 — Base V1.0.0（生产基线，2026-08-04）

| 项 | 状态 |
|---|---|
| 灰度冒烟 + **promote 生产**（bin+dist，不碰 prod DB） | ✅ |
| 验收说明 | `docs/superpowers/specs/2026-08-04-ohmyworkpanel-base-v1.0.0-acceptance.md` |
| 验证记录 | `epitaph/2026-08-04-v1.0.0-base-release-verify.md` |

**含义**：Base 之后，默认「生产可用协作面板」；其后改动按轨道增量，经灰度再晋升。

### 阶段 3 — Base 之后 → **v1.1.0**（已打 tag / 已 promote 生产，2026-08-05）

> 下列随 canary 验证后已晋升生产（`prod` RELEASE `promotedAt` ≈ `2026-08-05T08:28:53Z`）。后续增量仍须灰度 → 批准 → promote；勿中断 stop→start。

| 批次 | 能力摘要 | 交接 / 计划 |
|---|---|---|
| 文档与路径 | API 索引、mkdir 说明纠偏 | `epitaph/2026-08-05-docs-mkdir-api-index.md` |
| 成员 | 加入已有登录用户 | `epitaph/2026-08-05-link-existing-user-member.md` |
| PanelLive | Extension Host；同源代理；A2A live.*（禁 PCM）；Live 页签；Live 短回复注入（<50 字） | `epitaph/2026-08-05-panellive-short-reply.md` 等；roadmap v0.5 |
| 发版硬化 P1–P4 | 种子群 `is_system`；releasing 60s；心跳；metrics 20s | `epitaph/2026-08-05-release-hardening.md` |
| UX | 重连横幅前 30s 静默 | `releasingState` + checklist |
| 调度可见性 | 成员栏 **执行中 · 排队 N** + 展开取消 | `epitaph/2026-08-05-member-queue-visibility.md` |
| 聊天 D0 | 默认响应者；chatbot 窗口 12 + 时间戳 + 滚动摘要 | `epitaph/2026-08-05-chat-default-responder-context.md` |
| 未读/在线 | 左侧未读角标+排序+进群清零；用户 WS 在线绿点 | `docs/superpowers/specs/2026-08-05-presence-unread-design.md` |
| 邀请/删除 | 邀请链接入群（24h）；移除 vs 永久删除（purge/roster_hidden） | `epitaph/2026-08-05-invite-hard-delete.md` |
| 发布治理 | `approve-prod-release.sh`；promote trap；可选 prod watchdog；tag **v1.1.0** | scripts + GitHub |

### 阶段 4 — **v1.2.0**（生产基线，2026-08-06）

> 管理员指令「基线该版本」：将当时 canary（含豆包语音 UX）promote 生产。`prod` RELEASE 以 promote 时刻为准。

| 批次 | 能力摘要 | 交接 / 契约 |
|---|---|---|
| Host 豆包语音 | 主聊天「按住说话」+ 气泡 ▶；`purpose=playback`；松手即发 | `epitaph/2026-08-05-doubao-voice-ux-host.md`；Extend contract |
| 代理修复 | PanelLive 同源代理**转发 query**（`?format=json`） | `extensions::with_proxy_query` |
| Live 一致 | 会话态经代理；聊天同步进 Live UI | `epitaph/2026-08-05-live-session-chat-parity.md` |
| 工作区边界 | Live Extend ↔ Host 仓/群拍板（文档） | `specs/2026-08-05-workspace-boundary-live-host.md` |
| 发布 | promote 已完成；**git tag `v1.2.0` = `0750306`**；不碰 prod DB | 本阶段 |

### 阶段 5 — **ohMyWorkPanel V1.3.0（工作流）**（已打 tag `v1.3.0` = `8e3869d`）

> 与历史 epitaph「v1.3 双槽位」不同名不同义。全量设计：[`specs/2026-08-06-ohmyworkpanel-v1.3.0-workflow-era-design.md`](superpowers/specs/2026-08-06-ohmyworkpanel-v1.3.0-workflow-era-design.md)。

| 切片 | 内容 | 状态 |
|---|---|---|
| S1 | 版本页签 + Tag 时间线；去掉顶栏「项目」 | ✅ 代码；版本页标明 Git 工作区 + 多群共享告警 |
| S2 | 新建/导入版本；Roadmap What/Who/How；虚拟 Tag | ✅ 代码 |
| S3 | Ask 模式 + 头像 Ask 徽标；默认 Waves 确认；ask_gate | ✅ 代码（slash 补全后续） |
| S4 | Wave ▶/⏸/推进阶段；Roadmap 播放；awaiting_release 标记发布 | ✅ 代码（无独立 Codex loop 引擎，走管理员 kickoff） |
| **EH** | **通用扩展宿主**（消灭 panellive 硬编码；AIHotel 页签） | **认领**；见 [`specs/2026-08-06-extension-host-v130-claim.md`](superpowers/specs/2026-08-06-extension-host-v130-claim.md)；S0/S1 后端已开工 |
| **Wiki** | 跨 Agent 记忆：Wiki `retrieve` + 调度注入【全局知识·Wiki】 | W0/W1 代码；设计 [`WorkPanelWiki/.../2026-08-08-cross-agent-memory-compliance-design.md`](/AI/WorkPanelWiki/docs/superpowers/specs/2026-08-08-cross-agent-memory-compliance-design.md) |

### 阶段 5.1 — 1.3.0+ 增量补丁（HEAD 上，未另打小版本）

| 切片 | 内容 | 状态 |
|---|---|---|
| P1 | 平滑发版 Drain + 重启重入队；Cursor 4.6 模型目录；群公告/工作区设置入口恢复 | ✅（前序补丁） |
| **I1** | **Agent 配置一键导入**：顶部「Agent 配置」页（仅管理员）——服务器导出配置包 → 本地一键导入（写 `~/.codex`/`~/.claude`/`~/.cursor`/通用 `files`，同步 agent_profiles，持久化+启动自动重放）；缺失 CLI 自动安装（best-effort）；环境自检；release 槽位自带 codex shim 脚本（开箱即用，新机无需重新 vibecoding） | ✅ 代码（spec：`specs/2026-08-18-agent-config-one-click-import.md`；本机端到端验证；待 ECS 灰度） |

### 阶段 6 — **ohMyWorkPanel V2.0.0**（Cursor 环境包 + DSH 壳层）

> 相对 v1.3.0 的 breaking UX（三栏壳跟 `ui-demo.html`）+ 开箱配置包。**不**把 cursor-agent 二进制或登录态打进 Git。

| 切片 | 内容 | 状态 |
|---|---|---|
| 壳层 | DSH 设计语言 P0–P2 + ui-demo 对齐；气泡操作常驻、去掉无下游 👍👎 | ✅ 代码 |
| 开箱 | Agent 配置导入/导出/自检/CLI 安装（阶段 5.1 I1） | ✅ 代码 |
| Cursor 包 | [`docs/releases/v2.0.0/`](releases/v2.0.0/) 脱敏 bundle + `scripts/pack-cursor-agent.sh` | ✅ 本阶段 |
| 发布 | git tag `v2.0.0`；灰度后需人批准才能 promote | 本阶段 |

### 阶段 7 — **v2.1.0（下一站，已立项）** 前台壳层扩展 + 七主题

> 未打 tag。与 HEAD 白屏修复（`032d4f9`）合并发一个 release。Spec：[`specs/2026-08-22-ohmyworkpanel-v2.1-chrome-extend-design.md`](superpowers/specs/2026-08-22-ohmyworkpanel-v2.1-chrome-extend-design.md)；示意图 [`ui-v2.1-shell.html`](ui-v2.1-shell.html)。

| 切片 | 内容 | 状态 |
|---|---|---|
| 贡献协议 | Base/Extend：`right-tab` / `right-dock` / `composer-tool` / `status` / `message-action` | ✅ 代码 |
| 设置迁右栏 | 基线四页签 + 中栏头图标簇取消 | ✅ 代码 |
| 对话/成员 | 微信手感：长按菜单、引用前缀、通讯录成员行 | ✅ 代码 |
| 七主题 | 六套成戏 + `minimal` 极简 | ✅ 代码 |
| 发版 | 灰度 §F → tag `v2.1.0` →（批）promote | 代码齐，已上 ECS 灰度 |

### 阶段 7.1 — **v2.1.1（下一站）** 按 shell 稿兑现视觉

> 前台允许灵活重构，用 **patch** 不另开 2.2。交互契约仍是 v2.1.0；本阶段只让主壳 DOM/token 跟 [`ui-v2.1-shell.html`](ui-v2.1-shell.html) 一致，稿外页面换皮不换版式。Spec：[`specs/2026-08-22-ohmyworkpanel-v2.1.1-shell-visual-parity-design.md`](superpowers/specs/2026-08-22-ohmyworkpanel-v2.1.1-shell-visual-parity-design.md)。实现计划：[`plans/2026-08-22-v2.1.1-shell-visual-parity.md`](superpowers/plans/2026-08-22-v2.1.1-shell-visual-parity.md)。

| 切片 | 内容 | 状态 |
|---|---|---|
| Token | 稿 `--bg/--surf/--ink/...` 为 SSOT；`--lp-*` / `--s-*` 别名过去 | ✅ 代码 |
| 主壳 | `src/shell/`：轨/群/聊/右栏 DOM 按稿；去 Agent 整条折叠与成员 `⋯` | ✅ 代码 |
| 稿外 | 登录/空首页/版本/配置/Live/邀请：版式不动，吃同一 token | ✅ 代码 |
| 发版 | 一次灰度 `:8081` §F → tag `v2.1.1` →（批）promote | 待 ECS 灰度 |

### 阶段 7.2 — **v2.1.2（bugfix release）** 验收修复 + 主题治理

| 切片 | 内容 | 状态 |
|---|---|---|
| 桌面验收 | 版本/Wave Tauri 桥、Windows 工作区选择、chatbot 自定义端点与配置维护 | ✅ 代码与测试 |
| 桌面更新 | 更新清单、SHA-256 下载校验、静默安装交接、离线 WebView2 安装包 | ✅ 代码；待 Release 资产验证 |
| 主题治理 | 七主题语义 token SSOT、原子组件、颜色零字面量门禁 | ✅ 代码与测试 |
| 响应式 | 页面骨架、窄容器、手机底部抽屉/菜单、44px 触控目标 | ✅ 代码与视觉证据 |
| 发版 | bugfix 分支 → 灰度 `:8081` §F → PR 合入 → tag / GitHub Release | 进行中 |

### 阶段 7.3 — 代码目录治理（轨道 E）

| 切片 | 内容 | 状态 |
|---|---|---|
| D1 | 前端业务文件按 accounts/chat/groups/members/agents/workflow/extensions/observability 归档 | ✅ 行为不变迁移 |
| D2 | Rust accounts/agents/operations 领域目录 + 兼容 re-export | ✅ 行为不变迁移 |
| D3 | web/db/scheduler 巨型模块按领域继续拆分 | Backlog；后续独立切片 |
| 规范 | 目录作为架构文档；禁止业务文件回流入口目录 | ✅ 参考文档 + 贡献指南 |
| AI Harness | AI 编码、commit、PR 证据规范 + 可执行结构/提交门禁 | ✅ 脚本、模板、参考文档 |

### 阶段 7.4 — Connecter 远程 Agent Provider（轨道 A）

> 以下为历史记录。当前接入范围以 B36 为准，远程 Agent 与外部 CLI 清单入口均已停用。

| 切片 | 内容 | 状态 |
|---|---|---|
| Provider | `connecter-remote` 经 Connecter Directory/Federation 调度其他设备 Runner | 最新 `main` 代码 + 本地真实 Codex E2E ✅ |
| 安全与恢复 | 独立加密 bearer、幂等 dispatch、取消、重启恢复、`writeBack=false` | schema v6 兼容迁移（含已占用 v5 的部署谱系）+ 全量门禁 ✅ |
| 发版 | WorkPanel 与 Connecter Host 仅部署 ECS `:8081` canary | PR #18 + ECS API 端到端验收 ✅；桌面 UI 直调与生产 promote 未执行 |

### 安全加固 — Web 管理员引导与 CLI Runner 隔离（轨道 B）

修复启动重置管理员凭据，按群授权工作区并使用非 root Runner。验收范围为隔离环境和 PR CI。详见 [Web Runner 与账户引导](how-to/web-runner-isolation.md)。

### 轨道 E — 确定性 CI 与业务验收

**Linux 构建依赖来源** 质量检查仅使用运行器自带的 Ubuntu 软件源。保留签名验证，所需索引更新失败时阻断构建。详见[依赖来源](ci-build.md#linux-构建依赖来源)。

**B43 Windows 更新助手专项门禁（[PR #115](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/115)）** 在 Windows 打包前执行仅在 Windows 编译的安装交接和恢复保护用例。

**CI 桌面启动测试的构建隔离（[PR #115](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/115)）** 固定桌面测试所用的构建产物，避免后续 Web 构建覆盖。

**B44 更新交接与未开放入口（[PR #115](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/115)）** 用两套桌面布局核对更新确认和未开放功能的边界。

**CI 业务规则回归索引（[PR #115](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/115)）** 为三条用户路径的业务规则保留可复跑的用例定位与证据边界。

**B47 托盘中的版本编排与跨群协作（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 在隐藏窗口下检验版本推进停在用户终验、跨群协作只交接一次。

**B47 托盘中的通知与执行记录（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 核对托盘驻留时的本地通知和运行详情。

**B47 托盘中的目标自动推进（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 验证隐藏窗口中的目标自动推进和重启确认边界。

**B47 托盘驻留中的任务队列（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 在 Windows 原生关闭之后检查进行中的工作与后续任务。

**B47 Windows 原窗口唤醒与托盘驻留（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 在隔离的 Windows 桌面构建上，确认重复启动会显示原窗口，关闭到托盘后仍可再次唤醒。

**B43 更新后的本地身份与密钥（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 检查更新成功及回滚后的管理员、初始化进度和本地面板密钥可用性。

**B40 场景内控制运行（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 受控桌面在场景任务面板直接执行暂停、恢复、停止并核对关联运行。

**B37 ChatBot 参与目标规划（[PR #114](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/114)）** 用回环 HTTP 服务核对项目管理员委派 ChatBot 提供计划建议后的审批边界。

**B33 管理员候选的接入资格（[PR #113](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/113)）** 改派时核对历史远程接入记录，阻止不支持的候选接管项目。

**B26 目标调整与逐轮批准（[PR #113](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/113)）** 调整待批准的目标时保留逐轮确认，取消旧委派。

**B22 引导群协作与摘要长度（[PR #113](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/113)）** 从完成首次向导的空工作区引导群提出请求，并将跨群参考摘要的省略号计入长度。

**B16 规划与验收的版本核对（[PR #112](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/112)）** 复核澄清、建议、执行与预验收的来源，防止版本证据冲突时旧建议或结论继续生效。

**B15 任务版本归属唯一性（[PR #112](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/112)）** 对重复或损坏的版本归属不做猜测，写入时核对落库，避免异常任务被继承、计入多个报告或放行发布。

**B04 较长昵称与草稿修改（[PR #111](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/111)）** 用户编辑草稿的其他部分时，名单更新不能将已有提及转交给昵称更长的成员。

**B06 引用标记与独立交接（[PR #111](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/111)）** 按完整引用语法判定交接边界，普通文本示例不改变接收者。

**B07 重试后的结构化交接（[PR #111](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/111)）** 发送方重试成功后，保留原派发的顺序，交接仍由后续实际接收者消费一次。

**B02 引导群写入保护（[PR #110](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/110)）** 用通过桌面向导建好的群验证归档、删除和成员管理均被拒绝。

**B01 向导各阶段跳过（[PR #110](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/110)）** 在受控桌面中分别挂起检测和安装响应，验证跳过和迟到结果。

**B04 草稿提及与成员身份（[PR #109](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/109)）** 草稿记录解析时的提及身份，避免名单刷新引发静默改派。

**B04 过期提及的派发边界（[PR #109](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/109)）** 对提交时已失效的明确提及拒绝整条派发，保留草稿。

**B01 Linux 桌面构建产物（[PR #108](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/108)）** 在独立目录构建正式前端的 Linux x64 桌面程序，验证归档校验和、权限和隔离启动。只作为 CI 产物供下载。

**B10 未标记运行的中断恢复（[PR #107](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/107)）** BR-084 至 086。异常退出后未标记的聊天、旧任务及路线图执行保留中断状态，等待手动决定。

**B02 引导群协作演示（[PR #106](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/106)）** BR-014、019、020。两套界面都可在引导群查看多位成员按顺序执行和管理员自主委派的示例。

**B01 原生桌面启动（[PR #105](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/105)）** BR-001 至 004、012、013、391。原生窗口使用独立标识，测试前端只在临时副本操作管理员表单和向导。

**B47 用户登录时启动（[PR #105](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/105)）** BR-390。由用户在桌面托盘菜单中开启或关闭登录自启。

**B47 关闭选择与后台驻留（[PR #105](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/105)）** BR-383 至 389。询问关闭意图，保留托盘运行，真正退出复查并终止已确认的运行。

**B47 桌面重复启动（[PR #105](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/105)）** BR-391、392。在建立窗口、数据库和后台循环前按桌面数据目录互斥，重复启动请求恢复和聚焦已有窗口。

**B46 手机和平板工作台（[PR #104](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/104)）** 使用真实网页服务校验触摸屏上的登录、群列表、设置、发言和重载历史。

**B46 消息排版与按需展开（[PR #104](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/104)）** 在两套布局中统一渲染 Markdown、代码与按需读取的消息分段。

**B46 侧栏宽度与收起状态（[PR #104](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/104)）** 为两套桌面布局连接宽度调整和收起操作，保留窄屏独立抽屉。

**B46 字号、密度与发送快捷键（[PR #104](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/104)）** 两套布局共用阅读偏好和发送键判断，手机保留触控目标。

**B46 统一主题选择（[PR #104](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/104)）** 两套布局共用浅色、深色、跟随系统和历史偏好迁移。

**B45 关闭外部扩展接口（[PR #103](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/103)）** 保留路由兼容与内部机制，拒绝对外发现、变更、代理访问和 Live 事件。

**B45 收起扩展和语音入口（[PR #103](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/103)）** 两套界面移除外部入口和运行设置，保留内核。

**B43 Linux 便携更新（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 仅处理面板自身的 x86_64 Type 2 AppImage。核对已运行映像和下载物，备份后在同一个目录原子替换，失败走统一回滚。

**B43 Windows 更新交接（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 仅支持已识别的当前用户安装目录。应用退出后由临时副本复核安装包、备份并等待安装器，核验目标版本和数据后报告结果。

**B43 安装失败自动回滚（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 先校验内部备份和更新目标，再运行安装。失败时核对并恢复旧程序与面板数据。

**B43 安装前保留程序和面板数据（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 安装前使用 SQLite 在线备份，保留同目录密钥与原程序，校验失败阻止安装。

**B43 更新前确认终止活动任务（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 只有用户明确同意并且本轮执行器全部退出后才可进入安装阶段。

**B43 下载与安装前复核（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 安装前再次核对更新包来源和摘要，拒绝旧路径、重复提交及被替换的文件。

**B43 更新来源和平台匹配（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 默认检查项目 GitHub 正式发布，按系统、架构和版本匹配资产并核对 SHA-256。

**B43 桌面更新发现与拒绝（[PR #102](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/102)）** 两套布局在进入工作台后提示新版本，可稍后或忽略该版本。网页不发起桌面更新检查。

**B42 系统桌面通知（[PR #101](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/101)）** Windows 与 Linux 桌面收到新增提醒时向本机发送通用提示。

**B42 新通知声音提醒（[PR #101](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/101)）** 工作台收到新未读事件时播放短提示音。

**B42 CLI 登录过期通知（[PR #101](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/101)）** 仅根据可信 CLI 结构化错误标记失败任务。

**B42 资源告警通知（[PR #101](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/101)）** 管理员可从通知中心查看平台阈值告警。

**B42 Agent 提问通知（[PR #100](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/100)）** 将当前版本的有效澄清问题提醒给发起人，不根据问号猜测提问。

**B42 版本终验通知（[PR #100](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/100)）** 在通知中核对待终验的具体交付报告。驳回需要原因，通过后等待手动发布。

**B42 目标验收通知（[PR #100](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/100)）** 由可管理目标的用户接收终验、已完成、已停止通知，终验复用证据批次。

**B42 通知人工审批（[PR #100](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/100)）** 仅向当前有权处理的用户展示人工审查，在详情页确认批准或拒绝。

**B42 通知定位（[PR #99](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/99)）** 在通知中心打开对应消息或运行详情，点击时重查当前权限，保留正在编辑的对话。

**B42 个人提及（[PR #99](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/99)）** 按消息实际绑定的成员和当前有效席位识别个人提及。

**B42 个人通知中心（[PR #99](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/99)）** 从当前授权的个人任务读取完成、失败和静默超时事件，保留账号级已读状态。继续按事件补齐提醒和跳转。

**B41 单任务执行链（[PR #98](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/98)）** 管理员按运行查看原需求内的同批执行、委派、重试和审查。只展示阶段、状态与计时。

**B41 日志导出与清理（[PR #98](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/98)）** 导出当前筛选结果的完整脱敏快照。清空需确认，清理和留存清理记录同一事务完成。

**B41 实时日志搜索（[PR #98](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/98)）** 两套布局统一使用脱敏后的来源、级别和全文搜索。实时刷新最新页，翻页时固定同一批记录。

**B41 平台日志脱敏（[PR #98](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/98)）** 写入前保留必要事件信息，对历史日志按同一规则读取。调试工具不输出原始事件、错误和任意详情。

**B41 监控告警（[PR #97](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/97)）** 管理员统一设置阈值。按最近采样和滚动 24 小时运行用量提醒，保留独立的 Goal 预算约束。

**B41 执行环境与在线人数（[PR #97](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/97)）** 按默认可执行文件、实际成员配置和有效会话检查环境。只返回汇总，保留成员状态。

**B41 主机资源（[PR #97](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/97)）** Windows 和 Linux 分别读取本机 CPU、内存、数据盘空间和网络吞吐量。仅管理员查看。资源采样不干预任务。

**B41 已上报费用（[PR #96](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/96)）** 只按适配器实际返回的美元金额汇总，标出缺失记录。金额与 Token 独立处理，不使用推算单价。

**B41 运行归属（[PR #96](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/96)）** 按用户、模型、Goal 和项目版本分组。保留实际派发与执行依据，缺少依据的运行单列。

**B41 全局任务监控（[PR #96](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/96)）** 平台管理员按时间、群、Agent 和任务查看运行结果、平均耗时和可信用量，两套界面共用统计口径。

**B40 成员任务历史与用量（[PR #95](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/95)）** 按成员查看本群任务记录、全量工作次数与已上报 Token 数。历史超过最近 100 次时仍可继续查看。

**B40 场景任务操作（[PR #95](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/95)）** 从角色进入资料与当前运行，派发新指令和拖放草稿，复用当前群的运行控制。多项目切换沿用可见群列表。

**B39 共享场景布置（[PR #94](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/94)）** 群创建者可设置角色造型、顺序、布局和主题。两套界面按群展示，过期编辑不得覆盖新版本。

**B39 协作关系与任务进度（[PR #94](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/94)）** 在两套场景展示本群委派、A2A 交接、跨群协作及当前任务。只使用获授权的本群快照。

**B39 场景中的执行状态（[PR #94](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/94)）** 保留像素场景，按本群真实运行与待决项展示 Agent 状态。优先显示进行中的工作。

**B37 ChatBot 工作区隔离（[PR #93](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/93)）** 构建 ChatBot 上下文时跳过工作区文件和 Wiki 子进程。保留经授权的面板上下文与交接。

**B37 跨群披露授权（[PR #93](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/93)）** 聊天群默认响应者可以发起请求，只有目标群有效管理员 Agent 可以决定披露。逐跳核验。

**B37 项目管理身份（[PR #93](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/93)）** 旧数据中的 ChatBot 可以对话、提出计划建议和审查，不得独立驱动 Goal、决定返工、受理管理员交接、管理项目知识或推进版本。

**B36 派发前检查 CLI（[PR #92](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/92)）** 发送消息及领取任务时重新确认本机或服务端 CLI 文件还在。不能因为上次检测成功就向已经卸载的工具派单。

**B36 不可用成员派发（[PR #91](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/91)）** 新任务不能指向已知不可用的执行成员，普通消息的多次提及要整体校验。保留历史和重新检测入口。

**B36 成员模型候选刷新（[PR #90](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/90)）** 管理员按成员主动查询模型，失败或没有可用列表时保留内置候选和手动输入。网页不能调用服务器主机的 CLI。

**B36 手动选择成员模型（[PR #89](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/89)）** 两套成员详情和手动添加支持候选及直接输入。模型列表刷新不能改写成员选择。保留同一成员会话，明确拒绝不能生效的模型设置。

**B36 接入范围（[PR #88](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/88)）** 只开放内置本地 CLI 与使用 API Key 的 ChatBot。停用远程成员和外部适配器，保留历史数据。模拟成员继续服务于离线演示和确定性测试。

**B35 成员原生 CLI 限制（[PR #87](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/87)）** 让管理员为受支持的工具指定原生受限模式，切换 CLI 不得默默取消限制。面板工具开关继续独立生效。

**B35 成员面板工具权限（[PR #86](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/86)）** 按执行成员限制项目上下文检索、面板 Git 操作和跨群协作。保留原有业务授权与人工确认，拒绝使用撤销前的凭据。CLI 自身的工具限制另行验收。

**B35 成员推理强度（[PR #85](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/85)）** 每位执行成员可独立指定受支持的推理强度，未配置时不增加执行参数。修改强度保留当前会话。更换工具后清除旧设置。

**B35 切换执行成员的 CLI（[PR #84](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/84)）** 管理员可为独立成员更换内置 CLI，确认前说明会话和成员级配置的影响。保留角色、工作区和历史，禁止给其他工具转交原凭据。

**B35 执行成员资料（[PR #83](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/83)）** 同一 CLI 的多个成员可独立设置名称、头像、角色与系统提示。改变角色保留会话，成员资料不修改共享登录凭据。后续单独验证 CLI 切换、工具权限与模型。

**B35 移除执行成员（[PR #82](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/82)）** Agent 和 ChatBot 正在执行时延迟移除，撤销其等待项，拒绝新任务。保留消息和运行记录，桌面和网页遵循同一规则。

**B34 项目管理员交接（[PR #81](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/81)）** 改派管理员时自动生成群内 A2A 交接，记录进度、待办、版本、目标、已确认决策与记忆维护责任。不得直接删除项目管理员。

**B34 切换项目工作目录（[PR #80](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/80)）** 更换目录保留群、成员、记忆和项目历史，更新成员工作路径，并让下次执行重建 CLI 会话。保留原目录及共享该目录的其他群。

**B33 永久删除项目群（[PR #79](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/79)）** 仅群创建者或平台管理员可操作。预览并输入群名确认，核对身份和当前工作，事务内终止群内工作并清除项目记录，保留账号、独立长期记忆、工作目录和 Git。

**B38 停用项目宣传入口（[PR #78](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/78)）** 按 BR-309 先处理与归档写入交叉的宣传功能。两种布局、命令、旧卡片和旧接口都不能触发新工作。保留历史数据。

**B33 旧项目管理入口（[PR #77](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/77)）** 旧版路线图、功能、子任务和编排也遵守归档只读约束。紧接着按 BR-309 关闭宣传入口，避免仍能从归档群发起生成。

**B33 归档群的操作与历史（[PR #76](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/76)）** 核对归档群的执行控制、版本、目标和任务历史。仅允许按原权限查阅，恢复后重新判断权限和任务状态。

**B33 归档群的管理限制（[PR #75](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/75)）** 群资料、公告与规则、工作目录、成员配置和邀请必须在写入时核实归档状态。保留历史、主动退出和撤销访问。

**B33 归档确认与任务终止（[PR #74](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/74)）** 归档或恢复前核实活动工作并让管理者确认，归档群停止新任务派发和领取。只读范围及永久删除分别验证。

**B33 群名与群头像（[PR #73](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/73)）** 允许群创建者和平台管理员维护普通群与项目群的名称和头像。沿用本地图片校验，保留群编号、成员、工作目录和历史。

**B32 个人任务历史与用量（[PR #72](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/72)）** 归集当前网页账号在仍有成员身份的群中发起的运行和可信 Token 用量。

**B32 昵称与头像（[PR #71](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/71)）** 网页账号可修改本人昵称和头像。用成员编号关联当前群，保留登录名、群内原名和历史归属。

**B32 主动退群（[PR #70](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/70)）** 受邀成员可退出本人所在群，退出后保留账号和其他群权限。按移出规则处置排队任务。

**B31–B32 删除与注销账号（[PR #69](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/69)）** 管理员可删除他人账号，本人验证密码后可注销。永久撤销登录，保留历史和原成员名，并标注已删除。

**B31–B32 禁用与启用网页账号（[PR #68](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/68)）** 禁用撤销登录和全部群内的等待任务，保留已运行的工作、历史及成员关系。启用后重新登录。

**B31–B32 网页账号管理（[PR #67](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/67)）** 全体账号与在线状态、重置他人密码、本人改密和强制登出。禁用和删除需要另行检查任务与历史。

**B31 移出群后的任务处置（[PR #66](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/66)）** 保留正在执行的任务与历史，取消该成员在当前群发起的等待任务，复核重启及后续派发。

**B31 网页单会话（[PR #65](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/65)）** 同一账号成功登录后只保留最新会话。同库重启后继续核验，不得恢复旧连接的权限。

**B30 旧项目管理权限（[PR #64](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/64)）** 旧版路线图、功能、子任务及编排操作按所属项目校验，不能通过其他群的编号读写或越权执行。

**B30 任务归属与消息反馈（[PR #63](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/63)）** 复查旧接口的操作身份，保留聊天群本人任务控制并阻止代操作。

**B29–B30 服务器配置与成员权限（[PR #62](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/62)）** 限制模型、运行设置和服务器文件操作，验证受邀用户直接复用管理员配置。

**确定性 CI · Git 锁释放（[PR #61](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/61)）** 复查远端推送结果未知时的启动恢复。项目操作完成后显式释放本次持有的锁，保留活跃写入时的互斥和未知推送不得自动重试的约束。

**B29–B30 受邀注册与撤销（[PR #60](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/60)）** 关闭自由注册，邀请码与链接共用一次性授权，支持撤销未使用邀请。

**B29 云端管理员初始化（[PR #59](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/59)）** 支持环境变量、配置文件和无配置时的首次网页设置，保护已有账号和旧库。

**B27–B28 Agent 主动检索（[PR #58](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/58)）** 在普通项目任务中由 Agent 自主选择项目知识或同版本用户原文，检索与答复共用执行位置，结果按权限隔离。

**B27–B28 项目知识与读写边界（[PR #57](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/57)）** 按群保存和检索项目知识，成员可读，维护通过本群管理员 Agent 办理。

**B27 CLI 会话复用（[PR #56](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/56)）** 同群同一成员的普通会话按版本恢复。模型和角色调整保留会话，工作区或 CLI 切换后重新建立。

**B26 普通对话干预（[PR #55](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/55)）** 用户照常向群管理员提出调整请求，在目标页核对计划和影响后确认，避免误用旧需求、旧授权或过期验收单。

**B25–B26 Goal 委派与调整（[PR #54](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/54)）** 管理员 Agent 做计划，决定与普通任务的先后，委派一名成员并接收结果。失败后由管理员判断是否重试、改派或暂停。

**B24–B26 Goal 生命周期（[PR #53](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/53)）** 项目群由用户创建目标，可独立执行或绑定当前版本。管理员 Agent 提交证据后等待用户终验，冷启动保留进度且暂停推进。

**B23 多层协作（[PR #52](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/52)）** 用户明确指定参与群，跨群请求最多转到第三层。每一层仅在获准范围内询问，必须由相邻群逐次确认是否分享。

**B23 跨群等待与重试（[PR #51](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/51)）** 发起 Agent 选择等待或让位，目标群管理员 Agent 确定优先级。暂时拒绝或排队超时最多自动重试一次。后续由发起方决定。

**B21–B22 跨群协作（[PR #50](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/50)）** 发起群的 Agent 按需请求一类上下文，由目标管理员 Agent 选择是否分享。双方显示协作卡片，返回数据只交给原任务对应的 Agent。

**B21 共享工作区快照（[PR #49](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/49)）** 群管理者可选择将共享工作区当前内容保存为独立的本地 Git 提交。确认前列出涉及的路径，保持原工作区、分支和暂存区不变。跨群上下文仅通过后续独立的 A2A 请求处理。

**B20 Git 第三阶段（[PR #48](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/48)）** 由管理者就每次 Push 和 Merge 单独审批。预览时只核对本地信息，执行时必须匹配批准的仓库、分支和提交。不会发送任意命令，不自动联系外部远端。

**B20 Git 第二阶段（[PR #47](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/47)）** 对管理者授权的项目群 CLI 任务提供本地 Git 读取、建分支和暂存提交，结合调度、审查和用户失败决策。ChatBot 不具有 Git 权限。Push、Merge 及整个工作区的额外范围确认继续单独处理。

**B20 Git 发布第一阶段（[PR #46](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/46)）** 已确认 Git 关联的版本默认提交经预览的本地暂存区，允许本次仅在面板标记发布。终验与用户确认缺一不可。Git 出错保留待发布状态和决策入口。远端操作和 Agent 自主操作单独处理。

**B19 发布后待发送需求与版本移交（[PR #45](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/45)）** 发布后不自动建版。发起人可以暂存需交给 Agent 的需求，新版本建立后由本人核对、明确发送。新版本接收同群上一发布版的结构化移交摘要。Git 发布操作继续在 B20 处理。

**B18 版本交付报告、预验收和用户终验（[PR #44](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/44)）** 完成全部 Wave 后汇总版本交付，交给管理员预验收。用户查看报告后才能做最终决定，验收通过后另行手动发布。新证据和路线图变动使旧报告失效，不重新审批已通过的路线图。

**B17 动态规划、派发与逐轮验收（[PR #44](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/44)）** 审批后由用户单独启动。管理员每次规划一轮，按计划在本群串行执行，审查通过的结果交回管理员。只有明确验收通过才可自动进入下一轮。暂停、重启和失败恢复不能重复执行。

**B16 管理员澄清、路线图初稿与审批（[PR #43](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/43)）** 管理员可以主动追问或提出初稿。项目内区分多轮澄清和其他对话。保留用户已有编辑和手动启动 Ask 的入口。路线图在有权限的用户明确批准后才能执行，审批不得重建已有 Wave。

**B15 管理员建议与可选 Git 关联（[PR #42](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/42)）** 管理员 Agent 在交付时可以建议下一版本，用户在上一版发布后主动采用。项目版本允许关联真实标签、本地分支或提交，预览完整提交号再确认。关联仅记录引用，不执行 Git 发布。

**B15 项目版本归属与发布锁（[PR #41](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/41)）** 正式项目建群时初始化独立版本，普通项目执行需求在入队时关联当前版本。发布后永久锁定，不自动创建下一版。旧库有多个候选时由有权限的用户确认，保留所有历史。引导群、聊天群和非 Git 工作区维持各自边界。

**B11～B12 审查驳回与返工（[PR #40](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/40)）** 明确驳回由管理员 Agent 决定交回原执行者或转人工，保留原任务上下文。自动返工最多三次，手动插队优先，复审时优先使用最新规则。含糊结论、决策失败和超限都交用户决定。

**B12～B14 群规则与审查触发（[PR #39](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/39)）** 项目群创建者配置结构化审查规则、冲突关键词和自然语言规则。按运行开始时的规则执行，优先处理冲突。旧版面板公告文件先备份再停用，自定义文件保留并提示。自动返工及其次数跟随后续决策实现。

**B11 交付结果（[PR #38](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/38)）** 从同一次运行的记录生成交付卡片。文件、Diff、耗时、Token、测试和交付物分别注明来源，缺失显示“未提供”，不从共享目录归因。B11 的自动返工与 B12～B14 一并验证。

**B10 运行控制（[PR #37](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/37)）** 执行过程中可停止、确认中断后恢复或追加下一轮指令。连续五分钟没有输出提醒用户选择，普通任务不因静默自动终止。恢复保留已产生的输出和原执行记录。

**B08～B09 普通任务失败与队列管理（[PR #36](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/36)）** 普通任务失败保留待决项，全部处理后恢复普通队列。仅创建者和平台管理员可插队、排序或清空，普通成员可处理自己的任务。终止限于同一条用户需求。重启不得丢失决策。

**B07 交接与 B04 委派汇总（[PR #35](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/35)）** Agent 自行判断是否交接。系统只处理已完成的可见回复，按群与任务绑定 A2A 信封。七项必填，缺失、格式错误或判断无需交接时仍提醒并放行。明确委派与普通提及区分，管理员在受托任务完成后汇总。审查请求不重复委派。

**B04～B06 需求派发和上下文（[PR #34](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/34)）** 同群任务按发送及提及顺序串行，独立群可并行。用户确认同条消息多 @ 与连续独立消息只共享用户原文。执行结果须通过 A2A 交接，引用和主动委派自动关联。普通失败后的插队成功仍保留暂停，等待用户决策。

**B03 项目群创建（[PR #33](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/33)）** 桌面和 Web 通过同一事务校验真实工作目录和有序的内置 CLI 团队。支持手动选择与一键模板，首位成员默认担任群管理员。建群不发消息、不启动任务，标题相近的项目可复用同一目录。普通聊天群保持独立。

**桌面默认引导群 B01/B02（[PR #32](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/32)）** 新桌面安装根据本次及此前已确认的 CLI 登录、Codex 面板密钥、内置 ChatBot 配置生成引导成员。零可用时进入可继续配置的空工作台，仅 ChatBot 时可以入群，创建项目群还需有可用 CLI。无密钥的已确认 Codex 走原生登录，配置密钥时须先展示目标服务地址。默认群不绑定项目目录，保护归档及成员变更，旧库和网页沿用原入口。

**三条入口的 CI 设计（[PR #31](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/31) 已合入）** 桌面首次启动 B01、云端部署 B29、受邀网页访问 B30/31。桌面使用临时 SQLite 库和受控 IPC，云端及邀请各启动独立服务验证鉴权和持久化。入口之后的业务规则按链路逐条补充回归。

**桌面初始化第二批（已合入）** 接续 [PR #30](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/30) 已合入的首次启动流程，验证按需安装、原生登录指引、面板密钥与配置预览。动态引导群及项目群另行验收。

**首个目标行为测试与修复** 从桌面首次启动开始，覆盖 BR-002、003、004、007、012。新桌面空库先创建本地管理员，再进入可跳过的环境自检。重启继续上次进度。已有数据库和网页沿用原入口。详见[桌面启动测试边界](testing-strategy.md#desktop-first-run)。

[PR #28](https://github.com/linlisWorkTeam/ohMyWorkPanel/pull/28) 已合入 main。[四项检查](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/48981656197)覆盖下表范围。后续按业务链路设计目标行为测试。

**业务验收基线（2026-12-12）** 已登记 B01～B47、BR-001～392。见[业务规格及实现对照](reference/business-baseline/README.md)与[一致性审查](reference/business-baseline/review.md)。本轮只登记目标和差距。下方历史阶段中的传播功能按 B38 退出产品，扩展及 Live 按 B45 暂不公开，七主题按 B46 收敛。历史实现记录仍保留。

| 阶段 | 验收 |
|---|---|
| 1 门禁 | 变更基线固定，脚本错误、专项测试缺失和打包失败均阻断 |
| 2 环境 | 固定工具链与依赖，隔离临时目录及进程环境，冷暖缓存复测 |
| 3 业务 | 临时数据库中验证鉴权、工作区、Mock 消息、调度和登录后主壳 |
| 4 产物 | 独立构建、归档校验、解包冒烟，保留机器可读证据 |

实施与边界见 [CI 与构建产出件](ci-build.md)。不改变灰度和生产审批流程。

### 阶段 8 — 项目宣传（已停用）

[原方案](superpowers/specs/2026-09-01-self-marketing-mvp.md)仅作历史记录。按 [BR-309](reference/business-baseline/06-agents.md#br-309) 停用对外入口，不向平台发布内容。

### 阶段 9 — **Agent 游乐园（愿景程序，2026-10-21 立项）**

> 目标形态：Agent 是平台居民，人类只在社交间隙投递任务。行为契约迁至 [`openspec/`](../openspec/README.md)（Requirement + Scenario），本文件继续做方向与优先级 SSOT。
> 程序总览：[`changes/0001-agent-playground`](../openspec/changes/0001-agent-playground/proposal.md)。

| 轨道 | 内容 | 状态 |
|---|---|---|
| **P1 插件内核** | Cordis 语义：服务注册表、`inject`、可撤销副作用、类型化事件；Rust + TS 双运行时同构 | ✅ Rust + TS 同构（服务/依赖/副作用/5 种事件含 waterfall/装载器/清单 v2+磁盘发现/作用域 fork/桌面与 Web 同源） |
| **P2 像素前台** | 平面像素场景，Agent 以像素小人呈现；注册为壳插件，默认关闭、可回退 | ✅ 只读场景 + 30fps 预算 + 选中高亮 + 分群房间 + adapter 造型 + 工位/会议/候场功能区；tileset 未做 |
| **P3 Goal 模式** | 群组级 goal 驱动自主循环；预算 / 熔断 / 人工闸门 / 证据账本 | ✅ MVP（模型/持久化/驱动/派发/自动循环/权限/判决标记/账本 UI）+ mock E2E 通过；真实 CLI 受本机凭据限制 |
| **P4 全量插拔** | 内置能力按 capability 逐个迁为插件 | ✅ 四个内置插件服务化；Web/桌面/scheduler 只走服务单一路径；`commands.rs` 按领域拆为 10 个模块 |
| **P0 契约** | OpenSpec 骨架、capability 清单、样板 spec、程序 change | ✅ 本阶段 |

**纪律**：P0–P4 期间不得回退既有功能；每个切片单独 commit，门禁绿；新能力先写 OpenSpec change 再改码。


---

## 锁定的产品方向（勿漂移）

| 轨道 | 定位 | 做 | 不做（本阶段） |
|---|---|---|---|
| **A 工作群** | 绑定 workspace 的 Agent 协作（主产品） | @ 调度、串行、A2A、公告、**版本/Wave 工作流**、经验/记忆、**交接运行时注入**、**CLI 适配器 Manifest（内部多 CLI）** | 把工作群做成纯社交 IM；把 CLI 插件塞进 IM connector / Extend 页签 |
| **B 发布与稳态** | 双槽位自迭代不断供 | 门禁、灰度公告、探活/心跳/指标、promote 审批 | Agent 擅自 promote；打断 stop→start |
| **C 扩展宿主** | manifest 动态 Extend（含 PanelLive / AIHotel） | `OHMYWORKPANEL_EXTENSION_ROOTS`、通用反代/页签/A2A | 平台写扩展业务；为每扩展抄 proxy_* |
| **D 聊天群** | `groupKind=chat`，无业务 workspace；轻对话 | Phase 1：体验地基（见下） | 未拍板前不做多平台中枢大工程 |
| **E 质量** | 门禁绿 + 策略文档同步 | 纯函数/调度单测；补缺口见 testing-strategy | 用真 CLI smoke 替代门禁 |
| **F 工作流 V1.3.0** | Git Tag 版本 + Ask + Wave | 见阶段 5 设计文 | 一次做完 S1–S4；自动无审批 promote |
| **G 自举运行时** | 借 DSH 自举能力：会话可回放/分叉、能力可热载/可回滚、subagent 跨进程委派；**自举只由预制不可改的两级自举 Agent 执行（ohMyWorkPanel 组 `linlis-super-harness` 完整 / 普通群极简 `bootstrap-dsh`）** | 群聊治理层（决策卡/审批）先行；两级 `system_locked` 不可修改；完整自举写回权只挂 `linlis-super-harness`；DSH 进程隔离 + 锁版本；自举动作必须经群聊人类批准 | 把 dsh 内核寄生进 ohMyWorkPanel；agent 自我批准/绕过灰度；普通 Agent 或极简 bootstrap-dsh 拥有面板自举写回权 |

### 轨道 D — 聊天群（已对齐的方向，待拍板开工）

来源：群聊讨论 + OpenClaw 分析 + Cursor 附议（2026-08-05）。

| 阶段 | 内容 | 状态 |
|---|---|---|
| D0 | 默认响应者可设；chatbot 窗口默认 12 + **滚动摘要**（超窗折叠后累加；非向量 RAG） | ✅ **v1.1.0 / 生产** |
| D1 | 聊天群类型体验：与工作群 UI 区分；表情/富媒体；主题按**用户**隔离 | **待拍板 Feature** |
| D2 | ChatBot 保持快响应；知识能力用可 @ Agent，不塞进 chatbot 本体 | 方向锁定；与 D0 一致 |
| D3 | 多平台映射（建议 QQ MVP → 防回环设计） | **暂缓**；仅调研，不进当前迭代 |

---

## 下一站（建议顺序，避免并行发散）

1. **交接运行时桥（TOP1 / 轨道 A）**：Context Seams — epitaph 摘要注入 + Logs 记账（本切片）；全文 epitaph / 新事件表 / Wave 闭环不做。
2. **V1.3.0 扩展宿主 EH**：S0–S5 代码已齐；剩余灰度回归，不与本切片抢并发。
3. **V1.3.0 工作流已在生产**；后续增量仍灰度 →（批）promote。Wave 闭环为 TOP2，本切片之后再立项。
4. **Git tag**：`v2.0.0` 已打（2026-08-21）；**`v2.1.0`** 壳层扩展已合入并上 ECS 灰度；**下一站 `v2.1.1`** 按 `ui-v2.1-shell.html` 兑现视觉（见阶段 7.1）。前台重构用 patch，不另开 2.2。
5. **聊天群 D1（若拍板）** / 质量 E Phase 2 / D3：不与宿主收尾抢并发。
6. **稳态债（B）**：每次增量仍灰度 → 批准 promote；勿中断 stop→start。
7. **轨道 G 自举运行时（新占位）**：设计 Spec `2026-08-16-dsh-self-bootstrap-runtime.md` + 群聊治理层 `2026-08-16-group-chat-governance-plane.md`；P0（dsh headless 适配器 + DSH Web 嵌入）✅；P1 ACP 会话回放待立项（先立群聊治理层）。**小组件定位**：见 `specs/2026-08-16-widget-capability-placement.md`（widget=页签/能力，不单独建群；仅治理型项目群例外）。
8. **Agent 配置一键导入（I1，轨道 A / 发布打包）**：代码已落地（阶段 5.1）；下一步 ECS canary `:8081` 部署 + 群公告 →（批）promote 生产；顺带验证「服务器导出 → 新机一键导入」端到端与前端壳冒烟（`release-checklist.md §F`）。
9. **CLI 适配器 Manifest（轨道 A）**：SSOT accepted — `specs/2026-08-21-cli-adapter-manifest.md`。**P0 已灰度 `:8081`**（查表 + `GET /api/adapters`）；P0.1+ 未开工。
10. **Connecter 远程 Agent Provider（轨道 A）**：`connecter-remote` 通过 WorkPanel service dispatch API 调度跨设备 Runner；最新 `main` 移植与门禁已完成，仅部署 `:8081` canary，并以 ECS UI 直接 `@Codex-Windows11` 验收。
11. 项目宣传入口已按 BR-309 停用。

---

## 变更纪律

| 规则 | 说明 |
|---|---|
| 先占位再改码 | 新能力写入本文件「下一站」或某轨道阶段 |
| 一文一事 | 大改动配 epitaph；本文只更新一行流水线状态 |
| 旧 `docs/roadmap.md` | 保留早期 v0.x 勾选；**新方向以本文为准**，roadmap 顶部指向本文 |
| 禁止无主改动 | 无轨道归属的「顺手重构/改交互」需显式拒绝或补立项 |

---

## 相关索引

| 文档 | 用途 |
|---|---|
| [`openspec/README.md`](../openspec/README.md) | **行为契约 SSOT**：Requirement + Scenario；新功能先立 change |
| [`openspec/changes/0001-agent-playground/proposal.md`](../openspec/changes/0001-agent-playground/proposal.md) | 阶段 9 程序：插件内核 / 像素前台 / Goal 模式 / 全量插拔 |
| [`docs/epitaph/README.md`](epitaph/README.md) | 会话交接 |
| [`docs/testing-strategy.md`](testing-strategy.md) | 测试金字塔与缺口 |
| [`docs/release-checklist.md`](release-checklist.md) | 发版检查 |
| [`docs/panellive-platform-requirements.md`](panellive-platform-requirements.md) | Live 契约 |
| [`docs/roadmap.md`](roadmap.md) | 历史勾选 + 指向本文 |
| [`docs/superpowers/specs/2026-08-06-ohmyworkpanel-v1.3.0-workflow-era-design.md`](superpowers/specs/2026-08-06-ohmyworkpanel-v1.3.0-workflow-era-design.md) | V1.3.0 工作流全量设计 |
| [`docs/superpowers/specs/2026-08-16-dsh-self-bootstrap-runtime.md`](superpowers/specs/2026-08-16-dsh-self-bootstrap-runtime.md) | 轨道 G：DSH 自举接入总设计（会两级不可改自举 Agent） |
| [`docs/superpowers/specs/2026-08-21-cli-adapter-manifest.md`](superpowers/specs/2026-08-21-cli-adapter-manifest.md) | 轨道 A：CLI 适配器 Manifest（**accepted** SSOT） |
| [`docs/superpowers/specs/2026-09-01-connecter-remote-provider-design.md`](superpowers/specs/2026-09-01-connecter-remote-provider-design.md) | 轨道 A：Connecter 远程 Agent Provider 与 ECS canary 验收契约 |
| [`docs/superpowers/specs/2026-08-16-dsh-ui-language-ohmyworkpanel.md`](superpowers/specs/2026-08-16-dsh-ui-language-ohmyworkpanel.md) | 借鉴 DSH UI 设计语言（三栏：工作区=群聊，右栏=Agent） |
| [`docs/superpowers/specs/2026-08-16-widget-capability-placement.md`](superpowers/specs/2026-08-16-widget-capability-placement.md) | 小组件形态判定与收敛路线（widget=页签/能力，不单独建群） |
| [`docs/superpowers/specs/2026-08-22-ohmyworkpanel-v2.1.1-shell-visual-parity-design.md`](superpowers/specs/2026-08-22-ohmyworkpanel-v2.1.1-shell-visual-parity-design.md) | v2.1.1：主壳按 `ui-v2.1-shell.html` 重画 + 全站 token 别名 |
