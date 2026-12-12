# B29–B34 云端、邀请、账号与群管理

[总表与判定口径](README.md) · [一致性审查](review.md)

按 2026-12-12 的本地源码核对。标有「推导」的细节来自调研整理，标有「待定」的边界仍需确认。代码链接指向本次快照中的核对位置。

<a id="b29"></a>

## B29 云端首次访问

服务器部署 → 公网 IP 与端口访问 → 管理员初始化 → 邀请成员

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-210"></a>BR-210 | 支持通过环境变量初始化云端管理员。 | 部分实现 | 环境变量指向密码文件。 [main_server.rs L59](../../../src-tauri/src/main_server.rs#L59) · [main_server.rs L141](../../../src-tauri/src/main_server.rs#L141) |
| <a id="br-211"></a>BR-211 | 支持通过配置文件初始化。 | 部分实现 | 可读取密码文件，未见独立管理员配置项。 [main_server.rs L63](../../../src-tauri/src/main_server.rs#L63) · [auth.rs L15](../../../src-tauri/src/accounts/auth.rs#L15) |
| <a id="br-212"></a>BR-212 | 无配置及环境变量时由首次网页访问者创建管理员。 | 实现冲突 | 预置锁定的 root，未见首次认领流程。 [auth.rs L168](../../../src-tauri/src/accounts/auth.rs#L168) · [db.rs L435](../../../src-tauri/src/db.rs#L435) |
| <a id="br-213"></a>BR-213 | 不开放自由注册。 | 实现冲突 | 注册路由无需邀请。 [web.rs L196](../../../src-tauri/src/web.rs#L196) · [web.rs L3167](../../../src-tauri/src/web.rs#L3167) |
| <a id="br-214"></a>BR-214 | 普通用户仅通过邀请加入。 | 实现冲突 | 邀请与注册独立，注册未核验邀请。 [web.rs L196](../../../src-tauri/src/web.rs#L196) · [web.rs L1172](../../../src-tauri/src/web.rs#L1172) |
| <a id="br-215"></a>BR-215 | 普通用户仅能访问受邀群。 | 部分实现 | 列表有成员过滤，任务和实时事件未见同等过滤。 [db.rs L958](../../../src-tauri/src/db.rs#L958) · [web.rs L1405](../../../src-tauri/src/web.rs#L1405) · [web.rs L768](../../../src-tauri/src/web.rs#L768) |
| <a id="br-216"></a>BR-216 | 普通用户不能创建群。 | 已实现 | 建群校验平台管理员。 [web.rs L419](../../../src-tauri/src/web.rs#L419) |
| <a id="br-217"></a>BR-217 | 普通用户不能修改 Agent 运行配置。 | 实现冲突 | 成员模型写入未校验管理员。 [web.rs L1285](../../../src-tauri/src/web.rs#L1285) |
| <a id="br-218"></a>BR-218 | 普通用户不能选择服务器工作目录。 | 实现冲突 | 群目录写入未校验用户管理权限。 [web.rs L2187](../../../src-tauri/src/web.rs#L2187) · [web.rs L2256](../../../src-tauri/src/web.rs#L2256) |
| <a id="br-219"></a>BR-219 | 复用服务器 CLI 和模型配置。 | 已实现 | 执行使用服务端工作区及成员模型。 [scheduler.rs L822](../../../src-tauri/src/scheduler.rs#L822) · [db.rs L1025](../../../src-tauri/src/db.rs#L1025) |

<a id="b30"></a>

## B30 邀请及成员授权

邀请 → 加入 → 群内操作 → 撤权

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-220"></a>BR-220 | 支持邀请链接。 | 已实现 | 支持生成、预览与接受。 [web.rs L1059](../../../src-tauri/src/web.rs#L1059) · [web.rs L1172](../../../src-tauri/src/web.rs#L1172) |
| <a id="br-221"></a>BR-221 | 支持输入邀请码加入。 | 未实现 | 有链接令牌，未见独立输码流程。 [InviteLanding.tsx L1](../../../src/accounts/InviteLanding.tsx#L1) · [web.rs L3170](../../../src-tauri/src/web.rs#L3170) |
| <a id="br-222"></a>BR-222 | 可邀请已有账号加入其他群。 | 已实现 | 支持关联现有用户。 [web.rs L935](../../../src-tauri/src/web.rs#L935) · [db.rs L799](../../../src-tauri/src/db.rs#L799) |
| <a id="br-223"></a>BR-223 | 链接只能成功使用一次。 | 已实现 | 条件绑定并记录消费，测试覆盖使用后失效。 [db.rs L1493](../../../src-tauri/src/db.rs#L1493) · [db.rs L3115](../../../src-tauri/src/db.rs#L3115) |
| <a id="br-224"></a>BR-224 | 链接无有效期限制。 | 实现冲突 | 当前 24 小时过期。 [db.rs L1334](../../../src-tauri/src/db.rs#L1334) · [db.rs L1463](../../../src-tauri/src/db.rs#L1463) |
| <a id="br-225"></a>BR-225 | 管理员可撤销未使用链接。 | 部分实现 | 移除关联成员会清理邀请，缺独立撤销。 [db.rs L1528](../../../src-tauri/src/db.rs#L1528) |
| <a id="br-226"></a>BR-226 | 受邀成员可阅读历史、发言及 @Agent。 | 已实现 | 支持历史分页及本人身份发言。 [web.rs L1359](../../../src-tauri/src/web.rs#L1359) · [web.rs L531](../../../src-tauri/src/web.rs#L531) |
| <a id="br-227"></a>BR-227 | 可查看执行过程、结果和 Diff。 | 部分实现 | 有运行和消息，未见统一 Diff 展示。 [web.rs L1405](../../../src-tauri/src/web.rs#L1405) · [RunDetails.tsx L89](../../../src/members/RunDetails.tsx#L89) |
| <a id="br-228"></a>BR-228 | 成员可停止自己的任务。 | 已实现 | 有取消入口，范围限制见下一条。 [web.rs L1415](../../../src-tauri/src/web.rs#L1415) |
| <a id="br-229"></a>BR-229 | 成员不得停止其他人的任务。 | 实现冲突 | 取消处理未核验发起人。 [web.rs L1415](../../../src-tauri/src/web.rs#L1415) · [db.rs L1898](../../../src-tauri/src/db.rs#L1898) |
| <a id="br-230"></a>BR-230 | 〔推导〕成员无权重排队列。 | 已实现 | 当前整体无重排功能，加入后须复查。 [scheduler.rs L142](../../../src-tauri/src/scheduler.rs#L142) |
| <a id="br-231"></a>BR-231 | 成员无权改群规则。 | 实现冲突 | 公告写入仅校验群访问。 [web.rs L2239](../../../src-tauri/src/web.rs#L2239) |
| <a id="br-232"></a>BR-232 | 普通成员不得创建、修改版本。 | 已实现 | 版本管理限定平台管理员或群主。 [web.rs L2579](../../../src-tauri/src/web.rs#L2579) · [web.rs L2698](../../../src-tauri/src/web.rs#L2698) |
| <a id="br-233"></a>BR-233 | 普通成员不得创建 Goal。 | 已实现 | 管理权限限制创建。 [web.rs L3469](../../../src-tauri/src/web.rs#L3469) · [service.rs L23](../../../src-tauri/src/goals/service.rs#L23) |
| <a id="br-234"></a>BR-234 | 普通成员不得发邀请。 | 已实现 | 添加成员校验管理员。 [web.rs L908](../../../src-tauri/src/web.rs#L908) |
| <a id="br-235"></a>BR-235 | 成员可以阅读项目记忆。 | 部分实现 | 能查经验，群记忆文件缺统一视图。 [web.rs L2114](../../../src-tauri/src/web.rs#L2114) · [memory.rs L52](../../../src-tauri/src/memory.rs#L52) |
| <a id="br-236"></a>BR-236 | 移除成员时立即撤销访问。 | 部分实现 | 成员失活影响群校验，未覆盖全部途径。 [web.rs L1091](../../../src-tauri/src/web.rs#L1091) · [db.rs L958](../../../src-tauri/src/db.rs#L958) |
| <a id="br-237"></a>BR-237 | 撤权覆盖历史、任务和已有实时连接。 | 实现冲突 | 历史校验成员，任务读取与实时转发未见逐群复核。 [web.rs L1366](../../../src-tauri/src/web.rs#L1366) · [web.rs L1405](../../../src-tauri/src/web.rs#L1405) · [web.rs L768](../../../src-tauri/src/web.rs#L768) |

<a id="b31"></a>

## B31 账号与设备管理

登录 → 会话互斥 → 管理用户 → 移出群

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-238"></a>BR-238 | 〔推导〕邀请码也须一次性、永久有效且可撤销。 | 未实现 | 缺独立邀请码管理。 [web.rs L3170](../../../src-tauri/src/web.rs#L3170) |
| <a id="br-239"></a>BR-239 | 一个账号只允许一个设备在线。 | 实现冲突 | 签发及验证未关联唯一设备。 [auth.rs L110](../../../src-tauri/src/accounts/auth.rs#L110) · [auth.rs L125](../../../src-tauri/src/accounts/auth.rs#L125) |
| <a id="br-240"></a>BR-240 | 再登录使旧会话失效。 | 实现冲突 | 未见轮换会话版本。 [web.rs L244](../../../src-tauri/src/web.rs#L244) · [auth.rs L125](../../../src-tauri/src/accounts/auth.rs#L125) |
| <a id="br-241"></a>BR-241 | 管理员可看全体账号和在线状态。 | 部分实现 | 有在线列表及可加入用户，缺完整管理视图。 [web.rs L365](../../../src-tauri/src/web.rs#L365) · [web.rs L855](../../../src-tauri/src/web.rs#L855) |
| <a id="br-242"></a>BR-242 | 管理员可重置他人密码。 | 未实现 | 未见管理路由。 [web.rs L3173](../../../src-tauri/src/web.rs#L3173) |
| <a id="br-243"></a>BR-243 | 可禁用及启用账号。 | 未实现 | 群成员失活不覆盖账号。 [web.rs L3173](../../../src-tauri/src/web.rs#L3173) |
| <a id="br-244"></a>BR-244 | 管理员可强制登出。 | 未实现 | 未见会话吊销。 [auth.rs L125](../../../src-tauri/src/accounts/auth.rs#L125) |
| <a id="br-245"></a>BR-245 | 管理员可删除账号。 | 未实现 | 成员移除与账号删除分离。 [web.rs L3225](../../../src-tauri/src/web.rs#L3225) |
| <a id="br-246"></a>BR-246 | 被移出群的用户已发起的运行中任务继续。 | 部分实现 | 移除未取消运行，缺明确保障。 [web.rs L1091](../../../src-tauri/src/web.rs#L1091) |
| <a id="br-247"></a>BR-247 | 被移出群的用户等待任务取消。 | 实现冲突 | 成员失活未按发起人清理排队任务。 [web.rs L1091](../../../src-tauri/src/web.rs#L1091) |

<a id="b32"></a>

## B32 账号生命周期

删除或禁用 → 处理任务和历史 → 个人自助

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-248"></a>BR-248 | 账号删除后保留全部历史。 | 未实现 | 仅有群成员处理，缺账号删除流程。 [db.rs L1508](../../../src-tauri/src/db.rs#L1508) |
| <a id="br-249"></a>BR-249 | 保留原姓名并标注已删除。 | 未实现 | 无已删除账号标记。 [db.rs L649](../../../src-tauri/src/db.rs#L649) |
| <a id="br-250"></a>BR-250 | 禁用时运行中继续，等待中取消。 | 未实现 | 缺账号停用联动。 [web.rs L3173](../../../src-tauri/src/web.rs#L3173) |
| <a id="br-251"></a>BR-251 | 管理员重置密码不强制登出。 | 未实现 | 未提供该重置流程。 [auth.rs L125](../../../src-tauri/src/accounts/auth.rs#L125) |
| <a id="br-252"></a>BR-252 | 用户可修改本人密码。 | 未实现 | 未见自助修改接口。 [web.rs L3168](../../../src-tauri/src/web.rs#L3168) |
| <a id="br-253"></a>BR-253 | 用户可改昵称和头像。 | 部分实现 | 有成员名称和颜色，缺账号级自助编辑。 [db.rs L649](../../../src-tauri/src/db.rs#L649) |
| <a id="br-254"></a>BR-254 | 用户可主动退群。 | 未实现 | 移除成员需要管理员。 [web.rs L1097](../../../src-tauri/src/web.rs#L1097) |
| <a id="br-255"></a>BR-255 | 用户可注销本人账号。 | 未实现 | 未见注销接口。 [web.rs L3173](../../../src-tauri/src/web.rs#L3173) |
| <a id="br-256"></a>BR-256 | 用户可查看本人任务历史和 Token 使用。 | 部分实现 | 运行按群查询，缺个人归集。 [web.rs L1405](../../../src-tauri/src/web.rs#L1405) |

<a id="b33"></a>

## B33 群生命周期

管理群 → 确认活动任务 → 归档恢复或永久删除

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-257"></a>BR-257 | 可改群名及群头像。 | 未实现 | 仅见创建信息及其他设置。 [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) · [GroupSettingsView.tsx L80](../../../src/groups/GroupSettingsView.tsx#L80) |
| <a id="br-258"></a>BR-258 | 可更换工作目录。 | 已实现 | 两端可更新路径。 [mod.rs L209](../../../src-tauri/src/commands/mod.rs#L209) · [web.rs L2256](../../../src-tauri/src/web.rs#L2256) |
| <a id="br-259"></a>BR-259 | 可更换管理员 Agent。 | 已实现 | 有管理员设置操作。 [members.rs L260](../../../src-tauri/src/commands/members.rs#L260) · [web.rs L1204](../../../src-tauri/src/web.rs#L1204) |
| <a id="br-260"></a>BR-260 | 支持归档和恢复。 | 已实现 | 切换归档标记。 [App.tsx L866](../../../src/App.tsx#L866) · [db.rs L1008](../../../src-tauri/src/db.rs#L1008) |
| <a id="br-261"></a>BR-261 | 正式项目群可永久删除。 | 未实现 | 有删除保护函数，未见完整删除入口。 [db.rs L624](../../../src-tauri/src/db.rs#L624) · [web.rs L3186](../../../src-tauri/src/web.rs#L3186) |
| <a id="br-262"></a>BR-262 | 归档只读，保留历史、任务和版本。 | 部分实现 | 标记保留数据，未统一限制写入。 [db.rs L1008](../../../src-tauri/src/db.rs#L1008) |
| <a id="br-263"></a>BR-263 | 归档后禁止发送和新任务执行。 | 实现冲突 | 派发路径未见归档检查。 [web.rs L508](../../../src-tauri/src/web.rs#L508) · [scheduler.rs L166](../../../src-tauri/src/scheduler.rs#L166) |
| <a id="br-264"></a>BR-264 | 存在运行中或等待中的任务、活动 Goal 时，归档或删除前必须确认。 | 实现冲突 | 归档直接写入。 [App.tsx L866](../../../src/App.tsx#L866) · [web.rs L1266](../../../src-tauri/src/web.rs#L1266) |
| <a id="br-265"></a>BR-265 | 确认后终止运行、排队任务和活动 Goal。 | 实现冲突 | 归档未联动清理。 [db.rs L1008](../../../src-tauri/src/db.rs#L1008) · [store.rs L319](../../../src-tauri/src/goals/store.rs#L319) |
| <a id="br-266"></a>BR-266 | 删除时清除群消息、任务、成员、版本、Roadmap 和规则。 | 未实现 | 缺级联清理流程。 [db.rs L624](../../../src-tauri/src/db.rs#L624) |
| <a id="br-267"></a>BR-267 | 〔待定〕删除群保留长期记忆、工作目录、Git 及账号。 | 未实现 | 未见删除中的保留策略，记忆归属待细化。 [memory.rs L32](../../../src-tauri/src/memory.rs#L32) · [db.rs L2313](../../../src-tauri/src/db.rs#L2313) |

<a id="b34"></a>

## B34 目录与管理员切换

切换工作区 → 重建会话 → 移交管理职责

| 规则 | 业务要求 | 核对结果 | 现状与源码位置 |
| --- | --- | --- | --- |
| <a id="br-268"></a>BR-268 | 换目录保留对话、任务和版本。 | 已实现 | 更新群路径，未清空关联记录。 [db.rs L1164](../../../src-tauri/src/db.rs#L1164) |
| <a id="br-269"></a>BR-269 | 换目录保留成员、规则和记忆。 | 部分实现 | 数据库记录保留，文件记忆随路径切换。 [db.rs L1164](../../../src-tauri/src/db.rs#L1164) · [memory.rs L52](../../../src-tauri/src/memory.rs#L52) |
| <a id="br-270"></a>BR-270 | 换目录重建全部 CLI 会话。 | 实现冲突 | 成员会话未随路径更新清除。 [db.rs L1164](../../../src-tauri/src/db.rs#L1164) · [db.rs L1808](../../../src-tauri/src/db.rs#L1808) |
| <a id="br-271"></a>BR-271 | 不删除原目录文件。 | 已实现 | 路径更新不清理旧目录。 [db.rs L1164](../../../src-tauri/src/db.rs#L1164) |
| <a id="br-272"></a>BR-272 | 更换管理员时经 A2A 交接。 | 未实现 | 直接修改管理员引用。 [members.rs L274](../../../src-tauri/src/commands/members.rs#L274) |
| <a id="br-273"></a>BR-273 | 〔推导〕交接进度、待办、版本、Goal、决策与记忆维护责任。 | 未实现 | 无管理职责交接内容。 [web.rs L1204](../../../src-tauri/src/web.rs#L1204) |
| <a id="br-274"></a>BR-274 | 不得直接移除管理员，必须先改派。 | 实现冲突 | 移除可把管理员清空。 [members.rs L229](../../../src-tauri/src/commands/members.rs#L229) · [db.rs L1531](../../../src-tauri/src/db.rs#L1531) |
| <a id="br-275"></a>BR-275 | 〔推导〕不支持克隆群。 | 已实现 | 建群路径未提供克隆。 [mod.rs L147](../../../src-tauri/src/commands/mod.rs#L147) · [web.rs L3177](../../../src-tauri/src/web.rs#L3177) |
