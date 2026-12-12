# B24–B28 Goal、会话与知识管理

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b24"></a>

## B24 Goal 自主推进

用户设目标 → 自主执行 → 判断结果 → 继续或暂停

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-176"></a>BR-176 | 支持 Goal 自主循环执行。 | 已实现 | 开启自动推进后周期驱动活动目标。 [autopilot.rs L34](../../../src-tauri/src/goals/autopilot.rs#L34) · [autopilot_loop.rs L42](../../../src-tauri/src/goals/autopilot_loop.rs#L42) |
| <a id="br-177"></a>BR-177 | 检查结果并调整后续行动。 | 部分实现 | 有轮次提示及结果判定，缺明确调整记录。 [driver.rs L158](../../../src-tauri/src/goals/driver.rs#L158) · [scheduler_adapter.rs L190](../../../src-tauri/src/goals/scheduler_adapter.rs#L190) |
| <a id="br-178"></a>BR-178 | Goal 可选择是否绑定版本。 | 部分实现 | 能独立创建，未见版本参数。 [service.rs L111](../../../src-tauri/src/goals/service.rs#L111) |
| <a id="br-179"></a>BR-179 | 仅用户创建 Goal。 | 已实现 | 创建须有人类管理权限，驱动者另行选择。 [web.rs L3457](../../../src-tauri/src/web.rs#L3457) · [service.rs L23](../../../src-tauri/src/goals/service.rs#L23) |
| <a id="br-180"></a>BR-180 | 不强制轮数预算。 | 部分实现 | 可设零表示不限，默认限制 20 轮。 [mod.rs L36](../../../src-tauri/src/goals/mod.rs#L36) · [GoalsPage.tsx L415](../../../src/goals/GoalsPage.tsx#L415) |
| <a id="br-181"></a>BR-181 | 不以 Token、费用或时长硬性终止。 | 实现冲突 | 默认有六小时与两百万 Token 上限。 [mod.rs L37](../../../src-tauri/src/goals/mod.rs#L37) · [mod.rs L286](../../../src-tauri/src/goals/mod.rs#L286) |
| <a id="br-182"></a>BR-182 | Agent 判断何时停止推进。 | 实现冲突 | 系统也会按预算强制终止。 [mod.rs L265](../../../src-tauri/src/goals/mod.rs#L265) · [mod.rs L269](../../../src-tauri/src/goals/mod.rs#L269) |

<a id="b25"></a>

## B25 Goal 调度与验收

唯一活动目标 → 管理员分派 → 提交证据 → 用户确认

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-183"></a>BR-183 | 每群只允许一个活动 Goal。 | 实现冲突 | 按目标 ID 持久化，未见同群启动互斥。 [service.rs L131](../../../src-tauri/src/goals/service.rs#L131) · [store.rs L82](../../../src-tauri/src/goals/store.rs#L82) |
| <a id="br-184"></a>BR-184 | 管理员 Agent 规划和调度。 | 部分实现 | 限定管理员驱动，计划和调度控制不完整。 [service.rs L90](../../../src-tauri/src/goals/service.rs#L90) · [driver.rs L158](../../../src-tauri/src/goals/driver.rs#L158) |
| <a id="br-185"></a>BR-185 | 管理员可委派子任务。 | 部分实现 | 有通用委派，未完整关联 Goal 轮次。 [service.rs L90](../../../src-tauri/src/goals/service.rs#L90) · [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) |
| <a id="br-186"></a>BR-186 | Agent 决定 Goal 与普通任务的相对优先级。 | 未实现 | 无对应优先级决策。 [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
| <a id="br-187"></a>BR-187 | 提交达成证据。 | 部分实现 | 记录摘要与轮次，缺终验证据清单。 [dispatch.rs L36](../../../src-tauri/src/goals/dispatch.rs#L36) · [store.rs L173](../../../src-tauri/src/goals/store.rs#L173) |
| <a id="br-188"></a>BR-188 | 最终完成须用户确认。 | 实现冲突 | 达成标记直接完成，现有测试要求立即完成。 [mod.rs L265](../../../src-tauri/src/goals/mod.rs#L265) · [mod.rs L356](../../../src-tauri/src/goals/mod.rs#L356) |

<a id="b26"></a>

## B26 Goal 异常与干预

失败自调 → 对话干预 → 持久化 → 用户恢复

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-189"></a>BR-189 | 子任务失败由管理员 Agent 调整。 | 部分实现 | 有结果判定，连续失败有硬上限。 [scheduler_adapter.rs L190](../../../src-tauri/src/goals/scheduler_adapter.rs#L190) · [mod.rs L302](../../../src-tauri/src/goals/mod.rs#L302) |
| <a id="br-190"></a>BR-190 | 管理员可重试或改派。 | 部分实现 | 有通用手段，缺 Goal 决策关联。 [scheduler.rs L1435](../../../src-tauri/src/scheduler.rs#L1435) · [mod.rs L122](../../../src-tauri/src/routing/mod.rs#L122) |
| <a id="br-191"></a>BR-191 | 用户通过普通对话插入干预指令。 | 部分实现 | 可给管理员发消息，未直接绑定目标。 [web.rs L508](../../../src-tauri/src/web.rs#L508) · [service.rs L90](../../../src-tauri/src/goals/service.rs#L90) |
| <a id="br-192"></a>BR-192 | 管理员理解干预并更新执行计划。 | 未实现 | 未见对话到计划变更的处理。 [driver.rs L158](../../../src-tauri/src/goals/driver.rs#L158) |
| <a id="br-193"></a>BR-193 | 〔推导〕对话可暂停、恢复、改目标、验收标准、约束或终止。 | 部分实现 | 页面支持部分操作，未见完整对话控制。 [service.rs L153](../../../src-tauri/src/goals/service.rs#L153) · [GoalsPage.tsx L252](../../../src/goals/GoalsPage.tsx#L252) |
| <a id="br-194"></a>BR-194 | 异常退出后保留已落库进度。 | 已实现 | 保存及加载目标和轮次。 [store.rs L161](../../../src-tauri/src/goals/store.rs#L161) · [store.rs L200](../../../src-tauri/src/goals/store.rs#L200) |
| <a id="br-195"></a>BR-195 | 重启不自动恢复，等待用户。 | 实现冲突 | 仍为活动且开启自动推进的目标会被扫描。 [autopilot.rs L44](../../../src-tauri/src/goals/autopilot.rs#L44) · [autopilot_loop.rs L42](../../../src-tauri/src/goals/autopilot_loop.rs#L42) |
| <a id="br-196"></a>BR-196 | Agent 决定停止时只暂停并等待用户。 | 实现冲突 | 现有完成或中止直接进入终态。 [mod.rs L266](../../../src-tauri/src/goals/mod.rs#L266) · [mod.rs L270](../../../src-tauri/src/goals/mod.rs#L270) |

<a id="b27"></a>

## B27 会话与长期记忆

群内复用 → 管理员维护知识 → 管理上下文

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-197"></a>BR-197 | 同群同一 Agent 始终复用 CLI 会话。 | 部分实现 | 取决于适配器，失败可重置。切换例外见 B34、B35。 [scheduler.rs L807](../../../src-tauri/src/scheduler.rs#L807) · [scheduler.rs L872](../../../src-tauri/src/scheduler.rs#L872) · [db.rs L1808](../../../src-tauri/src/db.rs#L1808) |
| <a id="br-198"></a>BR-198 | 项目有长期记忆。 | 已实现 | 工作区文件可持久化并读入。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [scheduler.rs L449](../../../src-tauri/src/scheduler.rs#L449) |
| <a id="br-199"></a>BR-199 | 仅管理员 Agent 维护。 | 实现冲突 | 经验写入允许其他群内身份，文件未体现独占维护权。 [web.rs L2084](../../../src-tauri/src/web.rs#L2084) · [memory.rs L32](../../../src-tauri/src/memory.rs#L32) |
| <a id="br-200"></a>BR-200 | 〔推导〕管理员 Agent 提炼、更新和管理项目知识。 | 部分实现 | 有追加及保存，缺提炼与维护流程。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [db.rs L2313](../../../src-tauri/src/db.rs#L2313) |
| <a id="br-201"></a>BR-201 | Agent 自行管理上下文窗口。 | 实现冲突 | 平台限制历史范围和记忆摘录。 [scheduler.rs L296](../../../src-tauri/src/scheduler.rs#L296) · [scheduler.rs L449](../../../src-tauri/src/scheduler.rs#L449) |

<a id="b28"></a>

## B28 知识检索

项目归类 → 按权检索 → 对话请求维护

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-202"></a>BR-202 | 统一共享知识库。 | 部分实现 | 文件记忆与经验查询分立。 [memory.rs L52](../../../src-tauri/src/memory.rs#L52) · [db.rs L2341](../../../src-tauri/src/db.rs#L2341) |
| <a id="br-203"></a>BR-203 | 按项目打标签。 | 部分实现 | 经验含群 ID 及标签，未覆盖文件记忆。 [db.rs L2313](../../../src-tauri/src/db.rs#L2313) · [scheduler.rs L359](../../../src-tauri/src/scheduler.rs#L359) |
| <a id="br-204"></a>BR-204 | 普通 Agent 可直接检索知识。 | 部分实现 | 有自动检索注入，缺主动检索入口。 [scheduler.rs L359](../../../src-tauri/src/scheduler.rs#L359) |
| <a id="br-205"></a>BR-205 | 普通 Agent 不可编辑知识。 | 部分实现 | 未见维护身份的统一写入检查。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [db.rs L2313](../../../src-tauri/src/db.rs#L2313) |
| <a id="br-206"></a>BR-206 | 知识可持久化并搜索。 | 已实现 | 经验按文本及标签查询。 [db.rs L2313](../../../src-tauri/src/db.rs#L2313) · [db.rs L2341](../../../src-tauri/src/db.rs#L2341) |
| <a id="br-207"></a>BR-207 | 〔推导〕存储介质不作为验收条件。 | 已实现 | 当前有文件及数据库，不据此锁定技术方案。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [db.rs L2313](../../../src-tauri/src/db.rs#L2313) |
| <a id="br-208"></a>BR-208 | 用户可以查看知识。 | 部分实现 | 有经验面板，未统一展示长期记忆。 [ExperiencePanel.tsx L1](../../../src/observability/ExperiencePanel.tsx#L1) · [web.rs L2114](../../../src-tauri/src/web.rs#L2114) |
| <a id="br-209"></a>BR-209 | 用户通过对话请求管理员 Agent 修改或删除知识。 | 部分实现 | 有消息与删除入口，缺管理员代办关联。 [web.rs L2125](../../../src-tauri/src/web.rs#L2125) · [web.rs L508](../../../src-tauri/src/web.rs#L508) |
