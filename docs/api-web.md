# Web API 索引（薄参考）

契约以 `src-tauri/src/web.rs` 为准；本文只做路由查阅，不维护完整 schema。

## 鉴权

| 路径 | 鉴权 |
|---|---|
| `GET /api/auth/setup` | 仅返回 `{required: boolean}`，表示是否等待设置云端管理员。 |
| `POST /api/auth/setup` | 提交 `{code, password}`，仅首次设置有效。成功后按原流程登录 root。无效密码返回 400，设置码错误返回 403，已设置返回 409。 |
| `POST /api/auth/login` | 使用已有账号和密码登录。 |
| `POST /api/auth/register` | 仅限受邀注册。提交 `{ username, password, inviteToken }`，成功即入群并返回登录会话。未完成管理员设置、无效或已使用邀请返回 403，重名返回 409。 |
| 其余 `/api/*`、`/ws` | `Authorization: Bearer <JWT>`（login 返回） |

每个 Web 账号只保留最新登录会话。新登录成功后，旧令牌请求返回 401，现有实时连接收到关闭码 4001。浏览器通过 `/ws?token=…` 发起连接。失败登录不替换当前会话。同库重启时会话继续有效，升级前缺少会话记录的用户须重新登录一次。

字段命名：JSON 多为 **camelCase**。

## 网页账号管理

| 方法与路径 | 权限与入参 |
| --- | --- |
| `GET /api/admin/accounts` | 平台管理员。返回账号数组，每项含 `id`、`username`、`isAdmin`、`isSelf`、`online`、`disabled`。 |
| `POST /api/admin/accounts/{id}/password` | 平台管理员重置他人密码，提交 `{newPassword}`。 |
| `POST /api/admin/accounts/{id}/logout` | 平台管理员强制他人登出，提交 `{}`，离线会话也会被撤销。 |
| `POST /api/admin/accounts/{id}/enabled` | 平台管理员提交 `{enabled: false}` 禁用他人账号，提交 `{enabled: true}` 启用。禁用撤销登录，保留成员关系及历史。各群运行中的任务继续，等待中的本人任务取消。启用后必须重新登录。 |
| `POST /api/admin/accounts/{id}/delete` | 管理员删除他人账号。提交 `{username}`，须与目标登录名相符。 |
| `POST /api/account/close` | 本人提交 `{currentPassword}` 注销。最后一位有效管理员不能注销，返回 409。 |
| `GET /api/account/runs?offset=0&limit=20` | 读取当前账号的任务历史和 Token 用量。`offset` 从 0 起，`limit` 取 1 至 50，默认 20。按运行创建时间和编号降序排列。 |
| `GET /api/account/profile` | 读取本人昵称和头像。默认返回 `{"nickname":"","avatar":null}`。 |
| `PUT /api/account/profile` | 提交完整的 `{nickname, avatar}`，返回保存结果。昵称最多 32 个字符。头像为 64 × 64 的 PNG 数据 URL，图片数据不超过 32 KiB。空昵称与 null 头像恢复默认。 |
| `GET /api/groups/{id}/account-profiles` | 查看当前群有效人类成员的非默认资料，返回 `{memberId, nickname, avatar}` 数组。 |
| `POST /api/account/password` | 当前用户修改本人密码，提交 `{currentPassword, newPassword}`。 |

个人任务历史返回 `{totalRuns, knownTokens, unknownRuns, runs}`。前三项是全部可见运行的总数、已知用量之和、未提供用量的运行数。没有有效用量时 `knownTokens` 为 null。每项运行包含 `runId`、`groupId`、`groupName`、`agentName`、`status`、`createdAt` 和 `tokens`。未知的 `tokens` 为 null。只能读取有可信发起人记录、且当时的本人群成员身份仍有效的任务。此处不提供按他人账号查询的参数。

删除和注销会永久撤销登录并保留原有历史。成员姓名标注「已删除」，原登录名不能重新注册。运行中的任务继续，等待中的本人任务取消。

上述密码变更不主动结束已登录会话。新密码至少 16 字节，不能全为空白。本人密码错误、密码过短或通过管理员接口操作本人返回 400。管理权限不足返回 403，管理目标不存在返回 404。

## 任务控制与反馈

群成员可以查看群内运行。停止、重试和人工审阅需要管理权限或任务归属证明。聊天群直接发起的任务按根消息核对发起者。后台任务缺少可信发起者时，仅群创建者或平台管理员可处理。

`GET /api/messages/{message_id}/feedback?member_id=...` 和 `POST /api/messages/{message_id}/vote` 要求请求人提供在消息所属群仍有效的本人成员编号。管理员也不能以其他人身份投票。投票请求使用 `member_id` 和 `vote`，后者可为 `up`、`down` 或撤票时的 `null`。

`POST /api/groups/{group_id}/leave` 接受空对象 `{}`。按登录者在本群的唯一有效用户身份退出，不能指定其他成员。非成员、群主、系统群和重复退出返回 403。退出不撤销网页登录或其他群权限，平台管理员仍有平台范围的权限。

主动退群、移出成员或将其从名册彻底移除时，本群内由此人发起且尚未执行的任务取消。已开始的任务执行至结束，保留历史。其他成员和其他群的任务不受影响。

## 文件系统（服务器本机）

以下目录操作及按服务器文件路径调用 `POST /api/ocr` 限平台管理员。成员可使用群内现有配置执行任务。修改成员模型、成员工作目录和全局运行参数也需要平台管理员权限。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/fs/list?path=` | 列目录；空或 `/` 从根浏览 |
| POST | `/api/fs/mkdir` | body `{ parent, name }` → `{ path }`；`name` 单段、禁穿越；不可在 `/` 下创建 |

选用路径须为服务器绝对路径（非浏览器本机）。可先浏览已有目录，再在其下新建文件夹。

## 群组 / 成员

### 项目管理员交接

平台管理员向 `PUT /api/groups/{group_id}/admin` 提交 `{"memberId":"目标成员编号"}`，目标须为同群活跃且可设置的 CLI Agent。已归档的群不可改派，项目管理员不可清空或直接移除。重复指定现任不会重复生成交接。

成功后返回群状态，订阅方收到 `group_updated`。每次改派都由平台写入 `project.manager.transfer` A2A 记录和一条署名为前任管理员的消息。在群状态的 `handoffs` 中按 `sourceMessageId` 关联交接卡片。交接不创建任务。新任第一次领取普通用户直接派发的任务时接收当时的交接摘要，后续执行仍按当前权限和状态判断。

### 监控费用口径

全局监控的每组统计和总计都包含 `knownUsdMicros` 和 `incompleteCosts`。前者是以百万分之一美元为单位的已上报估算值之和。没有金额时为 `null`，明确上报零元时为 0。后者是至少有一轮未上报金额的运行次数。部分缺失的运行仍会累计已知部分。

- Claude Code 读取 [结果事件的累计美元估算值](https://code.claude.com/docs/en/agent-sdk/cost-tracking) `total_cost_usd`。兼容 ChatBot 的服务可通过 `usage.cost_usd` 提供美元金额。只接受有限、非负的数值，不解释没有币种的费用字段。
- 同一轮的累计快照取最大值，已核验的上下文读取开启下一轮。仅接收当前输出关联的适配器回执。成员消息、交付声明和 Token 数不产生费用记录。
- 金额用于监控。订阅、折扣或供应商实际结算请查相应账单。

### 全局任务监控

仅平台管理员可读取 `GET /api/metrics/latest` 和 `GET /api/metrics/runs?from=0&to=86400000&by=group&offset=0`。读取时在数据库事务内复查会话和角色。主机没有采样时返回 404。历史采样保留记录时间。

任务统计按运行创建时间选择，`from` 和 `to` 是毫秒时间戳，包含起点，不含终点。日期由客户端按本地自然日换算。非法范围或参数返回 400。读取维度 `by` 可选 `global`、`group`、`agent`、`task`、`user`、`model`、`goal` 或 `version`。非全局维度按最近一次运行倒序，每页 20 项，`offset` 从 0 开始。

- `totals` 始终覆盖所选时段内全部群的记录，`rows` 按编号分组。每条任务运行独立计数。执行成员数包含时段内参与过运行的 Agent 和 ChatBot。
- 成功率和失败率的分母为已完成与已失败之和。平均耗时仅纳入这两类中起止时间完整且顺序有效的记录。`meanMs` 和 `knownTokens` 缺失时为空，缺失用量的次数见 `unknownRuns`。
- 发起用户来自派发时的登录身份或本机管理员身份。重试与委派、审查沿核验过的本群运行关系查找发起人。版本按运行绑定，Goal 按轮次记录。模型指请求的模型标识，不能证明服务端最终路由。没有明确模型的原生 CLI 不推断实际模型。
- 归属缺失或证据矛盾时对应维度单列「未确认」，编号为空。更换成员配置不会倒推历史请求。不返回任务正文、原始日志或事件载荷。

### 场景中的成员历史

`GET /api/groups/{id}/scene/history?memberId={memberId}` 查询有权访问的群中一名在场 Agent 或 ChatBot。按创建时间倒序每页最多 20 条。若返回 `hasMore: true`，下一次请求同时提供上一页最后一条的 `beforeRunId`。游标不属于此群此成员时返回 400。无权访问群、成员不在场或不是执行成员时返回 403。

每次读取同时统计该角色在本群全部运行的 `totalRuns`、`completed`、`running`、`queued`、`knownTokens` 和 `unknownRuns`。未获得可信的 Token 数据时返回空值。每条记录只有运行编号、状态、创建时间、耗时和已上报用量。耗时单位为毫秒，缺少起止时间时返回空值。

### 共享场景布置

`GET /api/groups/{id}` 可返回 `scene`。尚未布置时可省略。仅本群创建者能用 `PUT /api/groups/{id}/scene` 保存，完整示例如下。

```json
{
  "revision": "",
  "theme": "garden",
  "layout": "circle",
  "actors": [{ "memberId": "agent-id", "tone": "mint", "accessory": "ears" }]
}
```

首次传空版本，此后传上一次读取的版本。成功返回带新版本的完整场景，群内收到 `group_updated`。版本冲突返回 409，重新读取后再编辑。权限不符、系统群或已归档群返回 403。无效选项、重复角色和非本群在场 Agent 返回 400。

- 主题可选 `default`、`garden`、`ocean`、`sunset`。布局可选 `zones`、`rows`、`circle`。
- 配色可选 `default`、`mint`、`amber`、`blue`、`rose`。头饰可选 `default`、`headphones`、`crown`、`visor`、`ears`。
- 角色数组只决定展示顺序，未指定的在场 Agent 追加在末尾。每页最多 12 个角色。不会重排任务。

### 场景中的委派关系

`GET /api/groups/{id}` 有可验证的委派时返回 `delegations`。每项包含受托运行 `runId`、发出委派的成员 `fromMemberId` 和类型 `kind`（`task` 或 `goal`）。受托人从同一响应的 `runs` 取得。普通委派要求有完整的本群来源链，目标委派按当轮记录核对。仅显示当前窗口内的关系，省略字段时不从聊天内容或父任务猜测。

### 项目管理员身份

历史项目若把 ChatBot 记为管理员，`POST /api/goals/{goal_id}/start` 会返回 400。请先通过项目成员管理指定可用的本地 CLI。修复引用保留已有消息，不生成原管理员并未发出的交接。原任务不会因换人自动重新执行。

### CLI 文件检查

客户端提交普通消息时，服务端按 Runner 实际使用的工具位置核对程序文件。文件缺失时返回 400，不接收部分提及。等待期间丢失文件时，领取前再次拦截，修复后可手动重试。不会把服务端路径写进接口错误。

### 不可用成员与重新检测

向不可用的执行成员提交消息时，`POST /api/messages` 返回 400。显式提及、同条多次提及和默认响应均受检查。操作失败时不会为其中部分成员创建任务。修复后由用户重新发送。

平台管理员可通过 `POST /api/members/{member_id}/detect` 重新检测。网页检查服务器运行环境，不执行用户指定的程序，不返回路径、密钥或命令输出。检测成功不能代替登录确认。

### 刷新模型候选

平台管理员向 `POST /api/groups/{group_id}/members/{member_id}/model-catalog` 发送该成员的已知工具标识，例如 `{"expectedAdapter":"chatbot-custom"}`。请求中不填写服务地址或密钥。面板仅查询该成员已保存的服务，不从网页启动服务器 CLI。响应包含 `memberId`、`adapter`、`source` 和 `models`。来源为 `live` 时显示查询结果，`fallback` 时使用内置候选，仍可手动输入。提交选择需要另行保存。

### 手动选择成员模型

平台管理员向 `PUT /api/groups/{group_id}/members/{member_id}/model-choice` 发送 `{"expectedAdapter":"codex","expectedModel":null,"model":"my-model"}`。使用当前成员的适配器与模型原值，未设置的值用 `null`。清空时提交 `"model":null`。返回更新后的成员。遇到 409 请重新核对成员状态与模型。模型不必来自候选列表，保存时不发出付费请求。

### 成员接入范围

向 `POST /api/groups/{group_id}/members` 添加 Agent 时，从 `GET /api/adapters` 返回的内置目录选择。远程接入、旧远程凭据字段、自定义适配器和非空的 `executablePath` 均会被拒绝。服务器使用内置工具候选。API Key 聊天机器人使用独立的 `chatbot` 成员类型。旧的远程成员请保留需要的历史记录，再移除并重新添加受支持的成员。面板不会联络旧服务，外部任务的实际状态需要在原服务中确认。

### 成员原生 CLI 限制

平台管理员通过 `GET /api/groups/{group_id}/members/{member_id}/cli-limits` 获取 `memberId`、`adapter`、`restricted`。向同一路径发送 `PUT`，例如 `{"expectedAdapter":"codex","expectedRestricted":false,"restricted":true}`。提交时带上读取到的工具和限制状态。返回 409 时请重新读取并核对任务及当前配置。

默认沿用原生配置。开启后，Codex 使用只读沙箱，Claude Code 只启用指定内置读取工具，Cursor 使用 Ask 模式。限制改变后成员下一轮创建新会话。切换到受支持的工具会保留限制，其他工具需要先明确解除。面板代办权限单独设置。

### 成员面板工具权限

平台管理员可用 `GET /api/groups/{group_id}/members/{member_id}/panel-tools` 查看权限。向同一路径发 `PUT` 必须提供完整的三个布尔字段，例如 `{"contextLookup":true,"gitActions":false,"crossGroup":false}`。

| 字段 | 作用 |
| --- | --- |
| `contextLookup` | 允许成员申请检索项目知识和本版本用户历史 |
| `gitActions` | 允许成员申请由面板处理 Git 操作，ChatBot 始终关闭 |
| `crossGroup` | 允许成员参与面板的跨群协作，发送方和接收方都要符合条件 |

界面提交时还会把上次读取的三项布尔值放在 `expected` 中。与当前状态不符时返回 409，请重新打开设置后再操作。允许后，任务仍需通过原有权限与审批检查。已有运行或排队任务时请先等待处理。禁用再开启不会恢复旧申请的权限。切换 CLI 保留这些限制。这里只约束面板代办的操作，直接使用 CLI 的文件与命令权限需在工具环境中单独管理。

### 成员推理强度

平台管理员可用 `GET /api/groups/{group_id}/members/{member_id}/effort` 查看成员的推理强度。向同一路径发送 `PUT`，例如 `{"expectedAdapter":"codex","effort":"low"}`。返回对象包含 `memberId`、`adapter` 和 `effort`。强度可选 `low`、`medium`、`high`，显式传 `null` 恢复工具默认值。

Codex 和 Claude Code 使用独立参数。OpenCode 按选定模型附加变体，需预先选择不含 `#` 的 `provider/model`。想改为自带变体的模型时，先清除强度。实际支持的档位取决于工具版本和模型。服务拒绝时请核实配置，不会自动换模型或改用另一档。

工具已切换或已有运行和排队任务时，更新返回 409。与原工具不匹配或损坏的已存设置会阻止执行，管理员可明确清除。操作不修改 CLI 的全局配置。

### 切换成员 CLI

平台管理员可用 `PUT /api/groups/{group_id}/members/{member_id}/cli` 提交 `{"expectedAdapter":"codex","adapter":"claude-code"}`。目标可选 `codex`、`claude-code`、`cursor`、`opencode` 和 `dsh`。已有 OpenClaw 成员可迁出。更换工具前，先确认清除该成员各版本的会话及旧工具配置。切换后状态为 `unknown`，仍需安装、登录并重新检测。接口不运行工具，也不会修改本机 CLI 登录文件。

用同路径的 `/cli-setting` 替换末尾的 `/cli`，提交 `{"expectedAdapter":"claude-code","field":"model","value":"my-model"}` 可修改模型。明确传 `null` 可清空，网页不接受该接口设置密钥。两项操作成功时返回成员并通知 `group_updated`。工具已变化或有运行和排队任务时返回 409，请重新读取群状态。无管理权限或目标不可编辑时返回 403。

### 执行成员资料

群成员可通过 `GET /api/groups/{group_id}/worker-profiles` 查看活跃执行成员的头像。返回列表每项包含 `memberId` 和 `avatar`，没有头像时为 `null`。姓名与角色仍由群状态提供。

网页平台管理员可通过 `GET /api/groups/{group_id}/members/{member_id}/profile` 查看成员的完整资料，向同一路径发送 `PUT` 可整体更新以下四个字段。

| 字段 | 内容 |
| --- | --- |
| `displayName` | 成员名称，1 至 64 个字符，改名时避开本群已有成员 |
| `roleDescription` | 公开角色，最多 4,000 个字符 |
| `systemPrompt` | 专属系统提示，最多 8,000 个字符。会随任务发送给模型，切勿填写密钥 |
| `avatar` | 64 × 64 静态 PNG 数据 URL，传 `null` 可清除 |

成员正在运行时请等待结束再保存。群已归档、成员已停用或待移除时不可更新。角色、名称和头像的修改保留原有会话。

### 移除执行成员

平台管理员可用 `DELETE /api/groups/{group_id}/members/{member_id}` 停用成员，路径后加 `/purge` 可从名册移除。项目管理员必须先完成改派。操作保留已有消息、运行和审查记录。

Agent 或 ChatBot 有运行时，提交成功后群状态中该成员的 `runtimeStatus` 为 `retiring`。此时客户端会收到 `group_updated`，应停止向该成员派发新任务。该成员未执行的任务已取消，最后一项运行结束或重启恢复后完成移除。原交付等待审查且唯一待执行审查被取消时，转人工处理。

### 群管理与归档

### 切换项目工作目录

群创建者或平台管理员向 `PUT /api/groups/{id}/workspace` 提交 `{"workspacePath":"/srv/projects/demo"}`。使用服务器已有的绝对目录。普通创建者手动输入路径，目录浏览和新建权限保持不变。服务在提交事务内复核登录、成员资格、归档状态、运行和 Git 工作。成功返回群对象并通知 `group_updated`，客户端重新读取成员工作目录。

成员路径在新项目中保留相对位置。切换不移动文件，不创建子目录，不更改 Runner 授权。使用服务器 CLI 之前，主机管理员需要配置对应目录的授权，保证选定的成员子目录存在且可访问。项目知识跟随群，Web 服务不从旧目录提取文件记忆。

### 群管理与归档

### 永久删除项目群

正式项目群的创建者或平台管理员先请求 `GET /api/groups/{id}/deletion-preview`。预览含 `groupId`、`name`、`workspacePath`、`archived`、`running`、`queued`、`waiting`、`goals`、`confirmation` 和 `blockedReason`。存在阻止原因或缺少确认值时不能删除。

核对编号、目录、活动工作后，输入本次预览中的群名。以原会话发送 `DELETE /api/groups/{id}`，JSON 只含 `name` 和 `confirmation`。即使项目已归档或没有任务也需要确认。确认值专用于这次删除，有效期 5 分钟，服务重启后失效。成功返回 `{groupId}`，原访问者收到定向的 `group_deleted` 事件。403 表示无权操作，409 表示状态变化、存在无法中断的工作或异常关联。请求失败时先重新读取群列表，不自动重试删除。

此操作无法恢复。确认后会停止本群的工作并清除项目数据。账号、工作目录、Git 和文件记忆保留，已产生的外部修改不会回滚。数据库项目知识独立加密保留，依赖原数据目录中的密钥文件，其他项目不会继承。目前没有恢复到其他群的入口。

### 群管理与归档

归档项目保留旧路线图、功能、子任务及编排的原有查看权限。创建、修改、删除和编排控制都需先恢复群组。已归档群与其他项目共用工作目录时，按记录实际所属群判断。


归档期间，已加入本群的用户可按原权限读取消息、反馈、运行记录、版本与目标。不能通过之前打开的页面修改反馈、清空队列、重试任务、批准或终止目标。扩展开关和新的群扩展派发会返回 403，原会话的停止和取消仍按原权限处理。


归档期间，成员、群管理员、工作区和公告规则等配置接口拒绝写入。邀请预览返回不可用，接受邀请或通过邀请注册会返回 403，恢复群组后未撤销的邀请仍可用。管理员可撤销邀请或移出受邀人员，成员仍可主动退出。永久清除成员需先恢复群组。


归档前，群创建者或平台管理员按群编号请求预览。返回目标方向 `archived`、数量 `running`、`queued`、`waiting` 和 `goals`，以及 `confirmation`、`blockedReason`。若有阻止原因，应先按提示处理。若有确认值，向用户展示将终止的工作，确认后用原会话按原方向提交。确认值只在当前服务进程内有效，有效期 5 分钟。工作变化或确认失效时返回 409，重新预览并让用户再次决定。恢复后不会重启已取消的任务。资料中的 `canManage` 用于判断管理资格，已归档群即使可恢复也不能编辑群资料。

| 方法 | 路径 |
|---|---|
| GET/POST | `/api/groups`（GET 含 `unreadCount`；未读群优先排序） |
| PUT | `/api/groups/{id}/read`（进群清未读） |
| GET | `/api/presence` 的 `onlineUserIds` 仅返回本人及同群在线账号。平台管理员保留全局范围 |
| POST | `/api/presence/heartbeat` 延长在线状态，有效账号的可见范围同上 |
| GET | `/api/groups/{id}` 的 `isolatedCollaborationRunIds` 列出本群隔离运行。`collaborations` 的 `depth` 为 1 至 3，旧记录按 1 处理。`forwarded` 表示接收群正在转询。`holding` 表示当前是否实际保留执行位。卡片可包含 `waitMode`、`priority`、`attempt`、`nextRetryAt`（毫秒）。发起群的待人工卡片带本群 `runId`、`requesterMemberId`、一次性 `decisionId` |
| POST | `/api/groups/{group_id}/queue` 的 `collab_retry` 和 `collab_end` 需提交 `action`、`groupId`、原 `runId`、本轮 `decisionId`，由原发起人、群创建者或平台管理员处理 |
| GET | `/api/groups/{id}` 的 `reworks` 按运行 ID 返回轮次、公开意见、原任务及发起人。`collaborations` 按本群消息关联[跨群协作卡片](reference/group-collaboration.md)，无记录时可省略 |
| GET | `/api/groups/{id}/archive-preview?archived=true`（归档预览。恢复时用 `false`） |
| PUT | `/api/groups/{id}/archive`（提交 `{archived, confirmation}` 并返回更新的群。无活动时可省略确认值） |
| GET | `/api/group-profiles`（返回可见群的 `{groupId, name, avatar, canEdit, canManage}` 数组，含只读群） |
| PUT | `/api/groups/{id}/profile`（群创建者或平台管理员提交完整 `{name, avatar}`，返回更新后的单条群资料。系统群与归档群不可更新。名称去掉两端空白后为 1～64 个字符，拒绝控制字符。头像同个人资料格式，null 清除） |
| GET/PUT | `/api/groups/{id}/announcement`（群成员可读，仅创建者可写） |
| GET/POST | `/api/groups/{group_id}/rules`（[项目群规则与冲突处理](reference/project-rules.md)） |
| PUT | `/api/groups/{id}/workspace` |
| PUT | `/api/groups/{id}/archive` |
| GET/POST | `/api/groups/{group_id}/members`（GET 只读成员列表且不改变未读；POST `invite:true` → 待接受用户 + `inviteUrl`） |
| DELETE | `/api/groups/{group_id}/members/{member_id}`（软移除 `is_active=0`） |
| DELETE | `/api/groups/{group_id}/members/{member_id}/purge`（永久删除/隐藏 roster） |
| GET | `/api/invites/{token}`（无鉴权；邀请预览） |
| POST | `/api/groups/{group_id}/members/{member_id}/revoke-invite`（管理员撤销尚未接受的邀请，已接受时返回 409） |
| POST | `/api/invites/{token}/accept`（JWT；绑定当前用户） |
| GET | `/api/users/joinable?groupId=`（管理员；尚未加入该群的登录用户） |
| GET | `/api/groups/{id}/extensions`（Extend 列表 + health；`baseUrl` 为同源代理前缀） |
| PUT | `/api/groups/{id}/extensions/panellive` body `{ enabled }`（未就绪 → 409） |
| GET/POST | `/api/extensions/panellive/{*path}`（同源反代 PanelLive `:8790`，无 JWT） |
| POST | `/api/extensions/panellive/events`（`X-Panellive-Token`；禁 PCM；仅 WS，不写群消息） |
| POST | `/api/a2a/dispatch`（Live skills；禁 PCM；stop→cancel） |
| PUT | `/api/members/{member_id}/model` |
| PUT | `/api/members/{member_id}/workspace` |
| PUT | `/api/groups/{group_id}/admin`（`memberId`：活跃 agent **或 chatbot**；`null` 清除。聊天群=默认响应者；未设则无 @ 不兜底） |

添加 `kind=user` 成员时：

- **创建新账号**：`loginUsername` + `loginPassword`（用户名冲突返回占用错误）
- **加入已有账号**：`existingAuthUserId`（`users.id`）；无需密码；已在本群则 409
- **邀请链接**：`invite: true`（无需登录字段）；返回 `inviteUrl`/`inviteToken`/`inviteExpiresAt`。新链接的到期时间为 0，表示长期有效。旧链接保留原期限。邀请码与链接共用同一个令牌，成功后失效。

## 消息 / 任务

| 方法 | 路径 |
|---|---|
| POST | `/api/messages` |
| GET | `/api/groups/{group_id}/messages` |
| GET | `/api/groups/{group_id}/messages/{message_id}/parts/{channel}` |
| GET | `/api/groups/{group_id}/runs` |
| GET | `/api/groups/{group_id}/runs/active`（queued/running，重连 resync） |
| POST | `/api/groups/{group_id}/queue`（规则冲突、失败决策、等待队列、运行控制及[跨群协作](reference/group-collaboration.md)的人工决定） |
| GET | `/api/runs/{run_id}/delivery`（[单次运行的交付结果](reference/run-delivery.md)） |
| GET | `/api/runs/{run_id}/phases`（执行阶段） |
| POST | `/api/runs/{run_id}/review`（[人工审批与返工](reference/project-rules.md#审查和返工)） |
| POST | `/api/runs/{run_id}/cancel` |
| POST | `/api/runs/{run_id}/retry` |
| GET | `/api/health`（无鉴权；发布/重连探活） |
| GET | `/api/metrics/latest`（主进程 RSS/CPU；设置页 5s 拉） |

群状态和运行列表中的 `TaskRun.contextReads` 是可选的有序数组。每项仅包含检索类型 `kind`（`knowledge` 或 `history`）与返回条数 `count`，没有检索的运行省略此字段。查询指令和所选资料不会作为中间答复公开。见[Agent 主动检索](reference/project-knowledge.md#agent-主动检索)。

群状态和运行列表中的 `TaskRun.cliSession` 是可选的会话状态。取值为 `new`（新建）、`resumed`（复用）、`rebuilt`（失效后重建）、`unavailable`（无法复用）或 `isolated`（独立执行）。Web Runner 使用隔离主目录。成员、运行列表与群状态均不返回底层会话标识。详见[会话范围](reference/cli.md#普通对话的会话)。

## 已停用的宣传接口

项目宣传功能已停用。已登录的旧客户端请求原有列表、发起、详情、修订、批准和导出接口会收到 HTTP 410，不会读取或生成草稿。旧 `/market` 命令不能作为普通聊天请求发送。原有记录保留在本地数据库。

## 设置 / OCR / 预设角色

| 方法 | 路径 |
|---|---|
| GET/PUT | `/api/settings`（含心跳 Auto / 聚焦秒 / 后台秒） |
| POST | `/api/ocr`、`/api/ocr/base64` |
| GET | `/api/preset-roles` |
| GET | `/api/adapters`（仅内置 CLI 和离线模拟。忽略外部适配器清单，不接受远程 Agent） |

## 项目目标

读取要求群访问权。修改要求群创建者或平台管理员权限。[目标状态与终验](reference/project-goals.md)说明范围和恢复规则。

| 方法与路径 | 行为 |
| --- | --- |
| `GET /api/groups/{group_id}/goals` | 列出本群目标。 |
| `POST /api/groups/{group_id}/goals` | 创建草稿。传 `groupId` 和 `objective`，可选 `versionId`、`autoAdvance`、`requireApprovalEachRound` 和旧版 `budget`。 |
| `GET /api/goals/{goal_id}` | 查询状态、轮次、计划与委派历史 `work`、`inFlightRunId`、`pauseReason` 和 `acceptance`。 |
| `POST /api/goals/{goal_id}/start` | 启动草稿或恢复暂停的目标。 |
| `POST /api/goals/{goal_id}/advance` | 请求推进一轮。入队后返回，查询目标获取后续结果。 |
| `POST /api/goals/{goal_id}/auto-advance` | 传 `enabled` 切换自动推进。 |
| `POST /api/goals/{goal_id}/approve` | 批准普通进展。 |
| `POST /api/goals/{goal_id}/acceptance` | 传 `goalId`、当前证据的 `decisionId`，以及 `decision` 为 `accept` 或 `return`，仅生效一次。 |
| `POST /api/goals/{goal_id}/change` | 传 `goalId`、`brief.proposal.decisionId` 对应的 `decisionId` 和 `decision`（`apply` 或 `reject`）。仅原请求人能采纳建议。可从目标的 `brief` 获取当前标准、约束、计划及历史。 |
| `POST /api/goals/{goal_id}/pause` | 暂停推进。 |
| `POST /api/goals/{goal_id}/abort` | 终止并保留历史。 |

## 项目版本

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/groups/{group_id}/version-board` | 当前版本、待确认的旧版本、管理权限、历史和 Wave |
| POST | `/api/groups/{group_id}/versions/{version_id}/select` | 多个未发布版本时确认唯一当前版本，其他历史只读 |
| POST | `/api/project-versions` | 手动创建或导入。已有活动版本时拒绝 |
| POST | `/api/groups/{group_id}/version-suggestions/{run_id}/accept` | 手动采用上一版管理员的有效建议并新建版本 |
| POST | `/api/project-versions/{version_id}/git/preview` | 传入 `kind` 和 `value`。返回完整提交号及 `previewId` |
| POST | `/api/project-versions/{version_id}/git` | `binding` 传完整预览对象，显式传 `null` 解除关联 |
| POST | `/api/project-versions/{version_id}/ask` | 手动发起当前版本澄清，传 `senderMemberId` |
| POST | `/api/project-versions/{version_id}/ask/cancel` | 退出澄清，保留已保存的路线图和聊天记录 |
| PUT | `/api/project-versions/{version_id}/roadmap` | 更新当前版本路线图。存在待审初稿时附上 `reviewedDraftRunId` |
| POST | `/api/project-versions/{version_id}/waves/approve` | 审批当前保存的路线图。需已结束澄清，且已填写 What 或一句话 |
| POST | `/api/project-versions/{version_id}/play` | 显式执行已批准的路线图，传 `senderMemberId` |
| POST | `/api/project-versions/{version_id}/pause` | 暂停当前版本的执行 |
| POST | `/api/project-versions/{version_id}/acceptance` | 发起预验收或提交终验决定。传 `senderMemberId`、`action` 和对应报告的 `reportId` |
| POST | `/api/project-versions/{version_id}/release` | 未确认 Git 关联时，用户终验通过后手动标记发布，之后锁定。不会自动创建下一版 |
| POST | `/api/project-versions/{version_id}/git-release/preview` | 已关联 Git 的版本通过终验后，管理者预览发布。传 `mode`，默认选择 `commit`，也可选 `workspace` 或 `panel`。返回 `previewId`、路径、源分支、基线、变更文件和提交信息。整个工作区快照另有服务端指定的 `snapshotRef` |
| POST | `/api/project-versions/{version_id}/git-release/confirm` | 本人确认时只传 `previewId`。按预览选择提交暂存内容、在独立本地引用保存整个工作区快照或仅记录发布。工作区快照不移动当前分支，不改原索引。均不自动推送 |
| POST | `/api/project-versions/{version_id}/git-release/recover` | 操作中断后由管理者发起核对。只补记有明确证据的已提交结果，不重做 Git 写入。看板 `gitReleases` 按版本展示最近状态 |

群状态的 `versionBindings` 按近期运行 ID 列出已知版本 ID，空时省略。缺失值代表没有已知归属。版本管理仅开放给该群创建者和平台管理员。

版本板的 `waveProgress` 按 Wave 展示管理员规划、逐项执行与验收。用户点击开始后首次派发，验收通过才自动进入下一轮。暂停不会中断已发出的请求。继续时沿用已结算的结果。原有手动推进接口不再允许跳过验收。

最后一轮完成后，版本进入 `awaiting_acceptance`。看板的 `acceptance` 按版本列出报告及预验收结论。`checking` 表示预验收正在进行。`pending` 时有权限的本人可传 `action=approve` 通过终验，或传 `action=reject` 和 1 至 2000 字的 `reason` 退回。`blocked`、`rejected` 或 `stale` 时传 `action=recheck` 重新预验收。旧待发布版本首次补验没有报告时省略 `reportId`。只有匹配当前交付的 `approved` 报告可用于手动发布。

版本板的 `clarification` 包含当前问答的发起人、管理员、提问列表和待审初稿。用户可以载入初稿后编辑，也可以保留原文。两种选择都要以当前初稿的 `runId` 确认保存。初稿已失效或换版时请重新读取看板。批准与启动分开，批准后编辑不会重置 Wave。

版本板的 `nextSuggestion` 是可采用的建议或当前版本的下一版提议，`gitBindings` 按版本 ID 返回已确认的本地引用。引用类型为 `tag`、`branch` 或 `commit`。确认时再次校验同一账号、版本、工作区、引用和提交号。Web 只在授权 Runner 内读取 Git。没有 Runner 时可以手动建版或解除关联。

## 版本切换与待发送需求

发布后到下一版本建立前，执行请求仍会被 `POST /api/messages` 拒绝。本人可以显式暂存。列表和操作只允许本人以该群活跃成员身份访问，平台管理员没有代发权限。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/groups/{group_id}/git-actions` | 群内可见的 Agent Git 操作和本人的处理权限。仅管理者可见待审批的仓库、源分支、提交号和目标。详见 [Git 操作](reference/git-operations.md) |
| POST | `/api/groups/{group_id}/git-actions/{id}` | 群创建者或平台管理员用列表返回的一次性 ID 对 `awaitingApproval` 传 `decision` 为 `approve` 或 `reject`。失败时可选 `skip`，仅 `canRetry` 时允许 `retry`。推送、合并重试仍须重新预览和批准 |
| GET | `/api/groups/{group_id}/waiting-requests` | 本人在该群的待发送列表，含原文、提及与目标成员 ID |
| POST | `/api/groups/{group_id}/waiting-requests` | 传 `senderMemberId`、`content`、`mentionMemberIds`。内容保留原有引用前缀 |
| DELETE | `/api/groups/{group_id}/waiting-requests/{id}` | 撤销尚未发送的请求 |
| POST | `/api/groups/{group_id}/waiting-requests/{id}/send` | 本人核对新版本后传 `versionId`。成功后移除待发内容，返回正式消息和运行 ID |

暂存不生成聊天消息或任务。若目标成员或版本发生变化，确认发送会失败并保留待发记录。版本看板的 `inheritances` 返回按版本冻结的移交摘要。只记录同群上一个已发布版本的来源、结构化决策、遗留事项、待办和有效交接。缺项返回空列表。

## 路线图 / 特性 / 编排

下列旧项目接口按目标记录所属群授权。有效成员可读取本群内容。创建、编辑、删除、启动和控制编排仅限未归档项目的群创建者与平台管理员。指定的成员及路线图必须属于本群，共用工作目录不授予跨群权限。暂停不会中断已启动的任务，继续时复用尚在排队、运行或待审的任务。

| 方法 | 路径 |
|---|---|
| GET | `/api/groups/{group_id}/roadmap` |
| POST | `/api/roadmap-items` |
| PUT/DELETE | `/api/roadmap-items/{id}` |
| POST | `/api/roadmap-items/{id}/start` |
| GET | `/api/groups/{group_id}/roadmap-orchestrations` |
| POST | `/api/roadmap-orchestrations/{id}/pause\|resume\|cancel` |
| GET | `/api/groups/{group_id}/features` |
| POST | `/api/features` |
| PUT/DELETE | `/api/features/{id}` |
| GET | `/api/features/{feature_id}/tasks` |
| POST | `/api/feature-tasks` |
| PUT/DELETE | `/api/feature-tasks/{id}` |
| GET | `/api/groups/{group_id}/roadmap-state` |

## 日志 / 经验 / Ops

`GET /api/experiences?groupId=…&query=…&limit=50` 在同一数据库事务中验证当前群访问权限并检索。其他群成员和已移除成员无法读取。原有的 POST 与 DELETE 路由对登录用户统一返回 403，桌面端旧写入命令也会拒绝操作。新增、修改和删除通过[项目知识请求](reference/project-knowledge.md)发送给管理员 Agent。

全局日志的读取、计数与清空仅限当前平台管理员，普通成员返回 403。

| 方法 | 路径 |
|---|---|
| GET/DELETE | `/api/logs` |
| GET | `/api/logs/count` |
| POST/GET | `/api/experiences` |
| DELETE | `/api/experiences/{id}` |
| GET | `/api/ops/release-status`、`/api/ops/job` |
| POST | `/api/ops/test-gate`、`/api/ops/deploy-canary`（promote 仍用脚本，不进 UI） |

## 实时

| 路径 | 说明 |
|---|---|
| `GET /ws` | 使用登录凭据建立 WebSocket。逐条检查当前群权限，移除成员后已连接的客户端也不再收到后续群事件。在线状态沿用 HTTP 的可见范围 |

## 相关

- 前端封装：`src/api-web.ts`
- 目录逻辑：`src-tauri/src/fs_browse.rs`
- 发布流程：群公告 + `docs/epitaph/2026-08-01-v1.3-prod-canary.md` + `docs/release-checklist.md`
- 灰度推包后 A2A 公告：`scripts/canary-announce-a2a.sh`（在 canary「灰度测试」群 `@` 管理员推送改动点）

### 主机采样

平台管理员可访问 `GET /api/metrics/host`。桌面端通过 `host_metrics` 查询本机，网页查询面板服务器。页面每 20 秒刷新，短时间重复查询复用 5 秒内的样本。只在请求时采样。

- `ts` 为 Unix 毫秒，`cpuPct` 为采样期间的 CPU 使用百分比。
- `memory` 和 `disk` 各含可用字节数 `available`、总字节数 `total`。磁盘取面板数据目录所在卷。
- `receivedPerSec` 和 `sentPerSec` 为非回环接口合计字节每秒，包含虚拟接口。不可用的字段返回 `null`。不返回主机标识、接口名、地址或路径。

### 执行环境与在线人数

`GET /api/metrics/runtime` 仅供平台管理员读取。桌面命令为 `runtime_metrics`。监控页每 20 秒更新。

- `onlineUsers` 按有效会话统计网页在线账号，有连接或心跳尚未过期才计入。桌面单用户模式返回 `null`。
- `runnerSupported` 标明当前环境能否使用本地 CLI。Web 本地 Runner 仅支持 Linux。
- `tools` 包含内置 CLI 名称和标识、默认位置检测结果 `installed`、活跃项目成员数 `members` 和受阻数 `blocked`。受阻包括已标记不可用、停用或配置的可执行文件不可用。文件检测不检验登录，不启动进程，也不改写状态。

### 监控告警

平台管理员在可观测页查看当前告警或修改全局阈值。页面打开时每 20 秒刷新。达到任一阈值时提醒，不自动停任务。独立设置的 Goal 预算仍生效。

- `GET /api/metrics/alerts` 返回当前阈值 `limits`、达到阈值的指标 `active`、未采集的主机指标 `missing` 和近 24 小时创建的任务用量。金额为估算值，数据不完整时仅汇总已上报部分。
- `PUT /api/metrics/alerts` 提交 `expected` 原阈值与 `limits` 新阈值。两者字段为 `cpu`、`memory`、`disk`（1 到 100 的整数百分比）、`networkMib`（任一方向 MiB/s）、`tokens` 和 `usdMicros`（百万分之一美元）。均为正整数。配置已更改返回 409，请重新读取。
- 桌面命令为 `monitor_alerts`、`save_monitor_limits`，复用本机管理员身份。阈值保存只修改面板配置。

### 平台日志脱敏

仅平台管理员可列出、统计和清理全局日志。新日志写入时移除自由文本，历史日志在返回前做相同处理。保留时间、级别、标准来源与事件摘要，运行阶段可含规范运行 ID 和计时，性能采样可含数值。未知来源统一显示为 `other`。

旧数据库和备份未重写，仍需按敏感数据保管。调试命令 `dblog` 仅显示摘要，不打印任务事件正文、错误正文或日志原始详情。群、执行成员、最近消息和聊天摘要只显示分类数量。

### 实时日志搜索

仅平台管理员可通过 `POST /api/logs/search` 或桌面命令 `search_logs` 查询。网页提交 JSON 对象，桌面将相同对象作为 `query` 参数。

- `text` 和 `source` 为可选字面子串，最长 128 字符，英文不区分大小写。全文查询只检查脱敏后的字段。`level` 可为 `debug`、`info`、`warn` 或 `error`。
- 返回 `entries`、`total`、`snapshot`、`expired`。每页默认 50 条，`limit` 最大 500，`offset` 从零开始。
- 翻页时带上原 `snapshot`。新写入的日志不影响旧页。清空后 `expired` 为真，请重新查询。最新页每 3 秒更新，翻页暂停刷新。

### 日志导出与清理

“导出筛选结果”保存当前查询快照下的全部匹配记录，格式为 UTF-8 JSON 数组。查询词本身不写入文件。清空使快照失效，请重新查询。

- 网页分批调用 `POST /api/logs/search`，授权失效或快照不一致时中止。桌面命令 `export_logs` 使用系统保存对话框，取消时不写入，只能新建 JSON 文件。
- “清空所有日志”需再次确认，包含筛选条件之外的记录。网页使用 `DELETE /api/logs`，桌面使用 `clear_logs`。成功后保留一条清理记录。清理或写入记录失败会回滚。

### 单任务执行链

管理员在可观测页选择任务运行维度，展开某条运行并点击“查看执行链”。网页使用 `GET /api/metrics/runs/{id}/trace`，桌面使用 `monitor_trace`。从同一需求中的任一运行进入均可查看完整链路，不受原统计时间窗口限制。

`linked` 表示已找到可验证的需求关联。缺少关联时只返回原运行。每个节点含运行标识、成员、类型、状态、计时、可确认的父运行和重试来源，以及按顺序排列的已知阶段。没有事件正文、任务指令、错误详情或模型输出。普通账号不能访问。

### 个人通知中心

桌面使用本机通知能力。新增未读消息与资源告警共用声音提醒的去重规则，向 Tauri 发送不含业务数据的应用内事件。系统只收到固定的面板名称和提示，不含群名、用户、正文、任务编号或工作区。Windows 使用通知区域，Linux 需要 /usr/bin/notify-send 及桌面通知服务。系统不可用时仍可查看通知中心。网页不调用系统通知。

声音由工作台本地生成，复用个人通知列表与管理员资源采样，不新增接口。首次成功读取静默建立基线。与工作台交互后，新增未读通知发出双音提示，同批多条合并。断网、恢复读取旧通知、标记已读以及已知超限期间的重复采样不响。提示音受本机与浏览器音频限制，不请求浏览器系统通知权限。

在本人失败任务上，内置 CLI 的 error 或 turn.failed 事件中 error.code 为 login_expired、session_expired 或 refresh_token_expired 时，显示 login_expired 通知并关联原运行。仅识别该面板约定格式，未承诺特定 CLI 版本一定提供。普通 401、自然语言、工具输出、ChatBot 和未匹配原输出的事件仍按普通失败处理。

桌面与网页平台管理员复用监控告警接口，每 20 秒在上次请求完成后再读取。超限期间每项只显示一次，可在通知中展开查看阈值。已读状态在本次打开工作台期间有效。没有采样、用量不完整且已知值低于阈值或读取失败时隐藏该项，保留已读状态。确认恢复后再次达到阈值才重新提醒。普通成员不请求平台告警。

`question` 提醒只发给当前澄清会话的发起人。点击“查看问题”读取管理员 Agent 最新的结构化问题。继续在原项目群中回复。后续轮次执行期间、生成草稿或群归档后不再展示旧问题。

`version_acceptance` 使用当前版本有效的预验收报告。只有在群内有本人席位且有管理权限的用户可以收到。点击“查看版本”核对交付证据、问题和风险。确认时使用该报告的 `reportId` 和本人的 `senderMemberId`，复用版本终验接口。批准后仍需另行手动发布。

`goal_acceptance`、`goal_completed` 和 `goal_aborted` 只对当前目标管理者可见。详情显示目标和相关证据。终验使用当前 `decisionId` 通过或退回，退回后保持暂停。历史目标缺少结束时间时不补发完成或终止提醒。

`review` 提醒对应转入人工的待审任务。点击“查看审批”核对公开答复，再选择批准或拒绝并确认。网页复用 `POST /api/runs/{run_id}/review`，桌面复用 `set_run_review`。取消不会更改任务，其他人已经处理的决定不能覆盖。

点击“查看消息”或“查看运行”打开对应详情。网页使用 `GET /api/notifications/{id}/target`，桌面使用 `notification_target`。只接受本人的有效通知标识，已失效或无权查看时不再返回正文。运行仅展示已完成的公开答复和运行状态。

收到群内其他成员的明确提及时，通知类型为 `mention`，携带 `messageId`。运行类通知仍使用 `runId`。未使用的标识为空。只写昵称、自己提及自己和已归档群不会生成提醒。

`GET /api/notifications` 返回当前账号最近 100 条可见通知，桌面命令为 `list_notifications`。完成与失败来自本人任务的终态，静默超时来自调度器当前仍有效的无输出警告。任务指令、输出和错误正文不进入通知。

`POST /api/notifications/read` 提交 `{"ids":["通知标识"]}`，桌面命令为 `read_notifications`。最多提交 100 个标识，忽略已失效和无权读取的项目，返回重新核对后的列表。不会更改群消息已读或执行状态。账号退出后不再显示其通知。
