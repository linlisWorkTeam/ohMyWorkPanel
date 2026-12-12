# B15–B23 版本交付、Git 与跨群协作

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b15"></a>

## B15 版本归属

创建项目群 → 确定当前版本 → 归集开发任务

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-113"></a>BR-113 | 有权限的用户可以创建版本。 | 已实现 | 版本表单与创建服务均存在。 [VersionView.tsx L87](../../../src/workflow/VersionView.tsx#L87) · [web.rs L2671](../../../src-tauri/src/web.rs#L2671) |
| <a id="br-114"></a>BR-114 | 管理员 Agent 可建议创建版本。 | 部分实现 | 可建议版本名，未见管理员主动发起建议流程。 [workflow.rs L373](../../../src-tauri/src/workflow.rs#L373) |
| <a id="br-115"></a>BR-115 | 每个项目群默认有进行中的版本。 | 实现冲突 | 建群未创建版本，界面支持空列表。 [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) · [VersionView.tsx L199](../../../src/workflow/VersionView.tsx#L199) |
| <a id="br-116"></a>BR-116 | 普通开发任务归入当前版本。 | 未实现 | 创建运行未关联系统当前版本。 [db.rs L1863](../../../src-tauri/src/db.rs#L1863) |
| <a id="br-117"></a>BR-117 | 临时需求和缺陷也归入版本。 | 未实现 | 未区分或归集此类任务。 [db.rs L1863](../../../src-tauri/src/db.rs#L1863) |
| <a id="br-118"></a>BR-118 | 同群只允许一个进行中版本。 | 实现冲突 | 插入前未限制已有活动版本。 [workflow.rs L282](../../../src-tauri/src/workflow.rs#L282) · [workflow.rs L350](../../../src-tauri/src/workflow.rs#L350) |
| <a id="br-119"></a>BR-119 | 支持关联 Git Tag、分支和 Commit。 | 部分实现 | 有标签和提交快照，未见独立的分支绑定。 [workflow.rs L296](../../../src-tauri/src/workflow.rs#L296) · [git_inspect.rs L95](../../../src-tauri/src/git_inspect.rs#L95) |
| <a id="br-120"></a>BR-120 | Git 关联可选。 | 部分实现 | 无仓库仍能创建，有仓库默认取 HEAD，缺显式解绑选择。 [workflow.rs L340](../../../src-tauri/src/workflow.rs#L340) |
| <a id="br-121"></a>BR-121 | 非 Git 项目可使用版本和 Wave 流程。 | 已实现 | 创建和确认不要求 Git 引用。 [workflow.rs L332](../../../src-tauri/src/workflow.rs#L332) · [workflow.rs L486](../../../src-tauri/src/workflow.rs#L486) |

<a id="b16"></a>

## B16 需求澄清

提出需求 → 管理员判断是否追问 → Roadmap 审批

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-122"></a>BR-122 | 管理员 Agent 自主判断是否进入 Ask。 | 部分实现 | 有用户启动的 Ask。 [VersionView.tsx L264](../../../src/workflow/VersionView.tsx#L264) · [workflow.rs L443](../../../src-tauri/src/workflow.rs#L443) |
| <a id="br-123"></a>BR-123 | 管理员与用户多轮问答澄清需求。 | 部分实现 | 有路由与提示，未验证多轮完成条件。 [workflow.rs L653](../../../src-tauri/src/workflow.rs#L653) · [workflow.rs L707](../../../src-tauri/src/workflow.rs#L707) |
| <a id="br-124"></a>BR-124 | Agent 生成 Roadmap 初稿。 | 部分实现 | 提示生成拆分方案，未形成可直接审核的草稿。 [workflow.rs L707](../../../src-tauri/src/workflow.rs#L707) |
| <a id="br-125"></a>BR-125 | 用户审核并修改 Roadmap。 | 已实现 | 表单可保存 What、Who、How 等字段。 [VersionView.tsx L103](../../../src/workflow/VersionView.tsx#L103) · [workflow.rs L401](../../../src-tauri/src/workflow.rs#L401) |
| <a id="br-126"></a>BR-126 | 仅用户批准后才能执行。 | 部分实现 | 有 Waves 确认，播放入口未独立核验用户批准。 [VersionView.tsx L283](../../../src/workflow/VersionView.tsx#L283) · [workflow.rs L486](../../../src-tauri/src/workflow.rs#L486) · [workflow.rs L612](../../../src-tauri/src/workflow.rs#L612) |

<a id="b17"></a>

## B17 Wave 执行

审批完成 → 动态拆解 → 分配 → 验收推进

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-127"></a>BR-127 | 执行期间动态拆分 Wave。 | 实现冲突 | 确认时替换整批 Wave，含预设拆分。 [workflow.rs L496](../../../src-tauri/src/workflow.rs#L496) · [workflow.rs L519](../../../src-tauri/src/workflow.rs#L519) |
| <a id="br-128"></a>BR-128 | 管理员 Agent 规划每轮任务。 | 部分实现 | 启动提示包含分配阶段，缺任务规划记录。 [workflow.rs L718](../../../src-tauri/src/workflow.rs#L718) |
| <a id="br-129"></a>BR-129 | 自动分配给执行 Agent。 | 部分实现 | 可借助提及委派，未见 Wave 关联派发。 [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) · [workflow.rs L718](../../../src-tauri/src/workflow.rs#L718) |
| <a id="br-130"></a>BR-130 | Wave 内遵守群串行执行。 | 实现冲突 | 不同 Agent 可同时启动。 [scheduler.rs L1550](../../../src-tauri/src/scheduler.rs#L1550) |
| <a id="br-131"></a>BR-131 | 管理员 Agent 验收每个 Wave。 | 部分实现 | 有验收阶段，推进未校验验收结果。 [workflow.rs L577](../../../src-tauri/src/workflow.rs#L577) · [workflow.rs L722](../../../src-tauri/src/workflow.rs#L722) |
| <a id="br-132"></a>BR-132 | 验收通过自动推进。 | 部分实现 | 能找下一轮，仍有手动推进步骤。 [workflow.rs L612](../../../src-tauri/src/workflow.rs#L612) · [VersionView.tsx L332](../../../src/workflow/VersionView.tsx#L332) |
| <a id="br-133"></a>BR-133 | 用户可在执行中编辑已批准的 Roadmap。 | 已实现 | 保存不限制执行中版本。 [VersionView.tsx L250](../../../src/workflow/VersionView.tsx#L250) · [workflow.rs L401](../../../src-tauri/src/workflow.rs#L401) |
| <a id="br-134"></a>BR-134 | 编辑后不必再次审批。 | 已实现 | 更新字段保留状态。 [workflow.rs L426](../../../src-tauri/src/workflow.rs#L426) |

<a id="b18"></a>

## B18 交付验收

全部 Wave 完成 → 预验收 → 用户终验 → 发布

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-135"></a>BR-135 | 全部 Wave 完成后管理员 Agent 预验收。 | 实现冲突 | 直接进入待发布判断。 [workflow.rs L597](../../../src-tauri/src/workflow.rs#L597) |
| <a id="br-136"></a>BR-136 | 用户最终验收。 | 实现冲突 | 发布前未验证终验状态。 [workflow.rs L597](../../../src-tauri/src/workflow.rs#L597) · [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |
| <a id="br-137"></a>BR-137 | 自动形成版本交付报告。 | 未实现 | 收尾只更新状态。 [workflow.rs L597](../../../src-tauri/src/workflow.rs#L597) |
| <a id="br-138"></a>BR-138 | 〔推导〕报告含需求进度、Roadmap、Wave、变更、交付物、测试、问题、风险、工作量、耗时及 Token。 | 部分实现 | 看板能查版本和 Wave，未聚合完整报告。 [workflow.rs L92](../../../src-tauri/src/workflow.rs#L92) · [VersionView.tsx L229](../../../src/workflow/VersionView.tsx#L229) |
| <a id="br-139"></a>BR-139 | 用户验收通过后才进入待发布。 | 实现冲突 | 触发条件为无未完成 Wave。 [workflow.rs L597](../../../src-tauri/src/workflow.rs#L597) |
| <a id="br-140"></a>BR-140 | 用户手动发布。 | 已实现 | 有显式标记发布操作，实际 Git 动作见 B20。 [VersionView.tsx L302](../../../src/workflow/VersionView.tsx#L302) · [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |
| <a id="br-141"></a>BR-141 | 发布后不自动创建下一版本。 | 已实现 | 仅更新当前版本。 [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |
| <a id="br-142"></a>BR-142 | 下一版本由用户主动创建。 | 已实现 | 有手动新建入口。 [VersionView.tsx L162](../../../src/workflow/VersionView.tsx#L162) |

<a id="b19"></a>

## B19 版本切换

发布锁定 → 下一需求 → 确认新版本并继承

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-143"></a>BR-143 | 无活动版本时新开发需求提示创建版本。 | 未实现 | 发送入口未见按开发需求检查空版本。 [web.rs L508](../../../src-tauri/src/web.rs#L508) · [workflow.rs L653](../../../src-tauri/src/workflow.rs#L653) |
| <a id="br-144"></a>BR-144 | 用户确认新建前等待执行。 | 实现冲突 | 可直接调度。 [web.rs L699](../../../src-tauri/src/web.rs#L699) |
| <a id="br-145"></a>BR-145 | 已发布版本永久锁定。 | 实现冲突 | 仍可更新内容或重新确认 Wave。 [workflow.rs L401](../../../src-tauri/src/workflow.rs#L401) · [workflow.rs L486](../../../src-tauri/src/workflow.rs#L486) |
| <a id="br-146"></a>BR-146 | 新版本继承上一版本上下文。 | 部分实现 | 可导入 Git 历史，缺上一版本移交。 [workflow.rs L296](../../../src-tauri/src/workflow.rs#L296) |
| <a id="br-147"></a>BR-147 | 〔推导〕继承架构决策、未解决问题、待办需求及交接信息。 | 未实现 | 无跨版本交接记录。 [workflow.rs L350](../../../src-tauri/src/workflow.rs#L350) |
| <a id="br-148"></a>BR-148 | 绑定 Git 时联动发布。 | 部分实现 | 可登记标签，未见发布操作编排。 [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |

<a id="b20"></a>

## B20 Git 操作

观察工作区 → 本地修改 → 审批远端操作 → 处理失败

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-149"></a>BR-149 | Git 发布方式可配置。 | 未实现 | 只记录发布标记。 [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |
| <a id="br-150"></a>BR-150 | 默认仅执行 Commit。 | 未实现 | 未见发布时发起提交。 [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |
| <a id="br-151"></a>BR-151 | Agent 可自主查看状态、Diff 和日志。 | 部分实现 | 可读取仓库快照，具体操作依赖 CLI。 [git_inspect.rs L95](../../../src-tauri/src/git_inspect.rs#L95) · [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) |
| <a id="br-152"></a>BR-152 | Agent 可自主创建 Git 分支和提交。 | 部分实现 | CLI 在工作区执行，缺统一能力契约。 [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) |
| <a id="br-153"></a>BR-153 | Push、Merge 前必须获得用户批准。 | 未实现 | 未见应用层按 Git 操作审批。 [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) · [mod.rs L328](../../../src-tauri/src/agents/adapters/mod.rs#L328) |
| <a id="br-154"></a>BR-154 | 禁止自动强推、执行 Reset 或删除分支。 | 未实现 | 未见统一拦截。 [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) |
| <a id="br-155"></a>BR-155 | Git 操作失败后由用户决定是否继续。 | 未实现 | 无 Git 发布失败待决状态。 [workflow.rs L638](../../../src-tauri/src/workflow.rs#L638) |
| <a id="br-156"></a>BR-156 | 不强制每群建立独立分支或 Worktree。 | 已实现 | 允许共享目录。 [workflow.rs L220](../../../src-tauri/src/workflow.rs#L220) · [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) |

<a id="b21"></a>

## B21 同目录多群

多群独立工作 → 必要时请求共享

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-157"></a>BR-157 | 同文件并行修改由 Agent 协调，系统不主动介入。 | 部分实现 | 可并行，未见 Agent 协调约定。 [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) · [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) |
| <a id="br-158"></a>BR-158 | 无跨群文件锁。 | 已实现 | 调度按群处理，目录可复用。 [scheduler.rs L115](../../../src-tauri/src/scheduler.rs#L115) · [workflow.rs L220](../../../src-tauri/src/workflow.rs#L220) |
| <a id="br-159"></a>BR-159 | 允许提交整个工作区，包括其他群的修改。 | 部分实现 | 共用工作树，提交能力取决于 CLI。 [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) |
| <a id="br-160"></a>BR-160 | 可请求其他群的对话和会话上下文。 | 未实现 | 缺跨群会话请求。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-161"></a>BR-161 | 可请求经验和记忆。 | 部分实现 | 有文件和经验读取，缺授权交付。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [db.rs L2341](../../../src-tauri/src/db.rs#L2341) |
| <a id="br-162"></a>BR-162 | 可请求其他群的 Roadmap、版本和任务。 | 未实现 | 群看板未接请求协议。 [workflow.rs L248](../../../src-tauri/src/workflow.rs#L248) |
| <a id="br-163"></a>BR-163 | 以上共享均经 A2A 完成。 | 未实现 | 现有分发面向 Live。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |

<a id="b22"></a>

## B22 跨群协作

发起请求 → 目标群判断 → 结构化回传

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-164"></a>BR-164 | 所有群均可发起跨群请求。 | 未实现 | 缺通用群间入口。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-165"></a>BR-165 | 请求不受同一目录限制。 | 未实现 | 同目录识别未扩展为跨目录协议。 [workflow.rs L220](../../../src-tauri/src/workflow.rs#L220) · [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-166"></a>BR-166 | 用 A2A 按需请求上下文。 | 未实现 | 有信封，缺业务请求及响应匹配。 [a2a.rs L16](../../../src-tauri/src/a2a.rs#L16) · [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-167"></a>BR-167 | 〔待定〕不自动读取其他群上下文。 | 实现冲突 | 共用目录时群记忆文件有串读风险。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [scheduler.rs L449](../../../src-tauri/src/scheduler.rs#L449) |
| <a id="br-168"></a>BR-168 | 目标群管理员 Agent 可接受或拒绝。 | 未实现 | 未见目标群决策状态。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-169"></a>BR-169 | 以 A2A 结构化返回结果。 | 部分实现 | 有分发结果类型，未覆盖跨群协作。 [a2a.rs L31](../../../src-tauri/src/a2a.rs#L31) |
| <a id="br-170"></a>BR-170 | 双方群聊均显示协作卡片。 | 未实现 | 未见跨群请求卡片。 [App.tsx L1539](../../../src/App.tsx#L1539) |

<a id="b23"></a>

## B23 跨群等待与重试

决定是否让出队列 → 排优先级 → 重试或升级

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-171"></a>BR-171 | 发起 Agent 决定占用执行位等待或挂起让位。 | 未实现 | 未见挂起后关联恢复。 [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) |
| <a id="br-172"></a>BR-172 | 接收群管理员 Agent 决定优先级。 | 未实现 | 缺协作请求排序。 [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
| <a id="br-173"></a>BR-173 | 〔推导〕被拒或超时自动重试。 | 未实现 | 未见跨群重试流程。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-174"></a>BR-174 | 〔待定〕达重试上限后转人工。 | 未实现 | 次数未定，不能套用审查返工上限。 [a2a.rs L111](../../../src-tauri/src/a2a.rs#L111) |
| <a id="br-175"></a>BR-175 | 〔待定〕跨群调用最大深度三层。 | 部分实现 | 现有配置限制群内委派，未覆盖跨群层数。 [db.rs L390](../../../src-tauri/src/db.rs#L390) · [scheduler.rs L1449](../../../src-tauri/src/scheduler.rs#L1449) |
