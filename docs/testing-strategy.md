---
date: 2026-08-05
topic: automated-testing-strategy
status: active
---

# ohMyWorkPanel 自动化测试策略

业务场景从[业务验收基线](reference/business-baseline/README.md)按链路查找。制定断言前先看[一致性审查](reference/business-baseline/review.md)和[后续业务决策](reference/business-baseline/decisions.md)，区分产品目标、现有实现和待确认项。

## 目标

在**不碰生产数据 / 不破坏双槽位发布**的前提下，用可重复的自动化门禁挡住关键回归，并把后续补测路径写清楚。

| 原则 | 说明 |
|---|---|
| 金字塔 | 单测为主 → 少量集成 → 极少手工/冒烟 |
| 门禁绑 canary | `deploy-canary.sh` **构建前**强制跑 `scripts/test-gate.sh` |
| 内存受限 | `CARGO_BUILD_JOBS=1`、门禁内 `NODE_OPTIONS=--max-old-space-size=768`、Rust 单测运行阶段子 shell `ulimit -v` ≈1.8GB |
| 不测真 CLI | Codex/Claude/Cursor 真机调用走尽力 smoke，**不进门禁** |
| 数据隔离 | 测试只用 tempfile / `data-canary`；永不写 `/AI/ohMyWorkPanel/data` |

## 当前验收（2026-12-12）

[CI 与构建产出件](ci-build.md) 记录触发条件和交付边界。实际用例数以每次运行的 `output/ci/suite.json` 为准。Linux 与 Windows 的条件编译会影响用例总数。

| 范围 | 阻断条件 |
|---|---|
| 每次门禁 | Harness 自测、脚本语法、归档故障注入、颜色、lint、双构建、Vitest、fmt、Clippy、Rust lib、扩展检查失败，或测试集为空 |
| Linux 专项 | 工作区挂载、Web 文件边界、root 降权与默认断网中任一测试缺失、未执行或失败 |
| 业务 | Rust 临时库验证同一 Agent 串行及重启后已取消任务不会再次执行。解包后用随机管理员密码验证匿名拒绝、旧密码拒绝、登录、Mock 消息与回复、重启持久化、Chromium 工作台显示 |
| 交付 | 两次 Linux 归档摘要不符、解压内容错误、Windows 安装包为空或清单校验失败 |

以下历史盘点保留原日期和当时结论。当前门禁范围以上表及 [test-gate.sh](../scripts/test-gate.sh) 为准。

## 三条入口的门禁

| 用户路径 | 执行位置 | 关键证据 |
| --- | --- | --- |
| 桌面首次启动 B01 | Rust 库测试、桌面生产前端 + 受控 IPC | [账号、环境和面板配置](#desktop-first-run)，与外部安装和登录隔离 |
| 云端自建 B29 | Linux 解包后的服务端和 Web，独立临时库 | [密码文件引导、浏览器登录、重启](reference/business-baseline/cloud-ci.md) |
| 受邀访问 B29～B31 | 同一解包产物，另起服务和临时库 | [受邀入群、授权范围、撤销与会话](reference/business-baseline/invite-ci.md) |

执行 `bash scripts/smoke-linux-server-package.sh <解包目录>` 时依次运行原有聊天冒烟、云端和邀请用例。任意脚本失败都会阻止打包检查通过。每条链路都列明尚未验证的目标，新增规则先记录失败，再在同一 PR 修复并保留断言。业务基线的核对结果保留为调研时点的快照。

## B21–B22 跨群协作

- 同目录和异目录均通过 A2A 显式请求，不能按路径自动共享会话。发起账号在两群的访问权、管理员、任务、版本和请求必须匹配。普通消息、引号、撤权、改派、失效回复、审查未通过和旧消息重放都不能传递资料。
- 管理员 Agent 在目标群只看到指定范围的有限上下文。接受时只回传明确授权的摘要。双方卡片按本群消息显示，请求待处理或拒绝时不显示目标群的内容。接收者以外的运行不能复用会话或看到私有结果。
- 在同一 WebSocket 连接上验证入群和移除前后群事件权限。以另一条可见消息作同步点，不靠固定延时断言。
- 核对临时 SQLite 事务、双方调度和重启、Web 访问控制、回环 ChatBot 和两种布局。所有外部调用使用受控替身。

## B21 共享工作区快照

- 两个项目群使用同一工作区，管理者主动选择整个工作区快照。验证已跟踪的修改、删除、新增、部分暂存及其他群的修改，忽略文件不进入提交。确认前重新扫描，范围或内容变化原审批失效。
- 每个版本单独保留本地快照引用。核对提交的父节点、文件内容、未改变的 HEAD、原索引和工作区。拒绝重放、撤权、重复写入。恢复时只核对原引用，缺失与无法读取分开处理。
- 面板内 Agent 的直接提交仍限暂存区，不施加跨群文件锁。Web 未授权时拒绝快照，浏览器核对两种布局下的影响提示、路径、目标和回执。

## B20 Git 推送和合并审批

- Push、Merge 不得复用任务成果审查或其他操作的批准。记录原请求和版本，只允许群创建者或平台管理员本人逐项处理。未批准、拒绝或撤权时均不执行。提示审批前能核对的来源、目标、SHA 和无法确认的事项。
- 预览只读取本地仓库和预登记目标。Push 只使用平台配置的 HTTPS 目标，单次普通推送一个分支，不随带标签、不调用用户仓库的钩子及凭据助手。未配置时失败，不向其他地址尝试。Web 还须得到独立 Runner 授权。
- Merge 只允许本地快进到没有被检出的已有目标分支。分叉、冲突、工作树占用均转人工。拒绝强推、重置和删除。
- 用临时仓库和测试专用的本地裸远端验证批准一次、拒绝、重复点击、重启、权限和目标变化、非快进拒绝及失败后重新审批。CI 不使用真实远端或真实凭据。

## B20 Agent 本地 Git 操作

- 真实临时库与本地仓库验证发起人、执行者、工作区、版本和审查有效性。最终输出才可触发，普通文本、引用、代码示例、多个冲突动作、审查者或已拒绝的输出不得写入。
- 状态、Diff、日志、创建分支和提交暂存内容均应受限于原群和已授权仓库。无操作时不额外访问 Git。ChatBot、Mock、引导群和无授权 Runner 不得取得仓库权限。
- 用户决定如何处理失败。未经批准不得推送或合并，强推、重置和删除分支没有执行入口。重启、重复点击、权限或仓库变更不得引起二次提交。

## B20 本地 Git 发布

- 未确认 Git 关联的项目保留手动发布。已确认关联的版本需要先通过终验、再由管理者预览本次发布方式。老发布入口不能跳过预览。默认只提交本地暂存区，显式选择仅记录时不改变仓库。
- 临时 Git 仓库验证分支和 SHA、暂存文件及部分暂存、锁和重放。预览期不能写 Git 对象。确认后不能改变已预览范围，不包含暂存区之外的文件，不触发钩子和外部过滤器。必须能识别没有暂存改动、冲突、失效引用和变更的工作区。
- 按用户、群、版本、终验报告、工作区与分支隔离。失败或中断后重启不得重复提交或静默发布。只有授权的 Web Runner 能够写入，不能因为拥有 CLI 网络权限而给本次操作开放网络。
- 浏览器覆盖两套布局上的发布方式、预览、失败后用户重新选择与已发布历史。测试只允许临时本地仓库，不连接外部 Git 服务。

## B19 发布后的需求和移交

- 无活动版本时，原消息入口保留对执行请求的拒绝，纯人聊、非执行口令和引导群不变。新增待发送请求只归本人和当前项目群。原请求、引用与有序提及可跨重启恢复，其他成员含平台管理员不得代发。暂存不写聊天历史、不入调度。
- 人工创建或采用建议后，发起人确认目标版本再发送。错版、归档、执行者改变或进入发布排空均须保留原请求并说明原因。重复发送不得重复入队，移除作者时清除其待发记录。发出后只生成一份正式消息及有序任务，也可由原发起人撤销。
- 人工创建、导入及采用建议均冻结本群上一发布版的移交。区分已验证的决策、未决事项、待办和有效的 A2A 卡片，明确标示未提供项。禁止导入未获批准的 Agent 输出、群外内容和私有思考。新旧版本不能借工作目录共享跨群内容。

## B18 版本交付与终验

- 最后一轮验收通过后自动汇总同一群、同一版本的交付证据，管理员另行预验收。验收问题、风险和自报内容与运行采集的证据分开。记录已知用量及缺失项，不根据共享目录推断归属。
- 管理员预验收明确通过后才可交由有管理权限的用户确认或退回。用户终验绑定当次报告，过时、重复、跨群、普通成员操作无效。异常回复、拒绝和失败保留原因，可修正后重试。
- 终验通过后仍需用户手动发布。路线图或版本交付发生变化要再次确认报告，已完成的 Wave 不重放，路线图无需重新审批。发布后的版本永久只读，后继版本需手动创建。老版本也不能单凭待发布状态绕过终验。

## B17 动态规划、派发与逐轮验收

- 审批只准备待规划的第一轮，兼容旧版显式指定的标题。点击执行才启动管理员规划。只有当前管理员本轮的明确计划可生效，成员与任务逐项校验，禁止部分派发。
- 各任务走现有群队列和审查，串行运行。只派发当前任务。任务结果经审查后汇总到本轮管理员，禁止伪造、串群、重复、跳步和空结果。手动插队不打断在途任务。
- 验收明确通过才自动进入新一轮或结束本版本的 Wave 执行。验收含糊、驳回或成员不可用时停止自动推进并说明原因。保留已完成记录和已批准路线图，人工处理后可恢复。
- 暂停期间不再启动后续步骤。在途结果只结算一次。重试、追加、审查、换人、取消、终止、重启和编辑路线图均不能放行过期答复。

## B16 需求澄清、路线图初稿和审批

- 项目管理员可对单独派给它的需求主动澄清，也可以直接给出初稿。明确的计划控制消息经过审查后生效。普通成员、其他 Agent、审查和委派回复不能冒用管理员。
- 问答按群、版本、当前管理员及真实需求发起人关联，重启恢复。旧回答、后来插话、其他群、已取消会话和私有思考不进入当前多轮上下文。取消或更换管理员后，晚到的回答不得重开。
- 草稿与已保存路线图分开，用户可编辑后保存或保留原文。保存不会自动审批，审批不会自动启动。Web 和桌面检查管理权限以及重复和过期操作。
- 没有可信批准时，不能通过 Wave 播放、推进、版本播放或聊天口令绕过授权。审批后允许修改路线图，保留执行进度与历史。

## B15 版本建议和 Git 引用

- 只有当前项目管理员最终交付的结构化建议可以进入版本页。验证未审、审查意见、管理员变更、重复、引用文本、同目录另一群和重启。不使用真实模型。
- 用户可以手动采用或忽略建议。采纳时校验来源仍是当前群最近发布的版本，并在建版事务内写入关联，不能重放或触发自动执行。
- 临时仓库验证标签、附注标签、本地分支和完整提交号。确认前移动引用或切换目录必须重新预览。拒绝无效引用和虚拟标签。无 Git 仓库或 Web 未授权 Runner 时，普通版本流程仍须可用。
- 旧导入和版本看板同样遵守 Web 工作区授权。两套前端布局检查预览、确认、解绑、历史只读及权限，避免因群切换或异步结果覆盖误写。

## B15 版本归属与切换

- 新建真实目录的项目群时写入且只写入一个初始版本，建群失败全部回滚。同目录两群互不影响。聊天群与系统引导群不自动建版本。
- 旧群从未建版时初始化。已有单一版本时沿用，多项冲突保留历史并提示选择。已有发布记录但无活动版本时保持空闲。
- 多人同时创建版本或导入只能一个成功。发布锁覆盖版本编辑、Ask、审批、Wave 和快捷命令。Web 按可信身份验证管理权限，桌面不信任伪造的客户端成员 ID。
- 普通项目执行、临时需求和缺陷在入队时记录版本，后续审查、委派、重试、返工保留归属。无活动版时提示下一步，用户确认前不创建可执行任务。不将版本强加给纯成员对话。

## B11～B12 驳回、返工与人工决策

- 让执行者、审查人和管理员分别完成运行。验证有效批准仅发布一次，明确驳回必须经过管理员，复审仍独立，含糊或互相矛盾的回复转人工。
- 临时库执行首轮和三轮返工。检查原上下文、当前规则、每条运行链的次数、手动插队优先和暂停不被穿透。验证重启、审批竞态、失败回滚和取消。
- 在回环 HTTP 测试中逐条核对请求。验证每轮使用独立运行且历史保留。拒绝使用外部模型作为门禁依赖。

## B12～B14 群规则与冲突

- 同一临时库使用相同工作区的两个群。检查新老写入口权限、群间隔离、同名自定义文件保留、面板原文件备份、重复执行和链接保护。Web 文件操作仍通过已授权 Runner。
- 任务开始时固定规则，等待中修改按新版本执行。覆盖指定执行者、关键词与全量审查，结构化优先。命中规则却无法指派独立审查人时等待人工。
- 冲突时暂停，发起人可修改或取消，仅群创建者可单次放行。覆盖权限、重启、重复操作、修改后仍有冲突和规则变更时重新判定。

## B11 单次运行的交付结果

- 临时库使用同一目录的不同项目和同一需求的不同运行，断言只有当前运行提供的文件、Diff、耗时、Token、测试及交付物才会显示。不读取工作区 Git Diff，也不按输出字符数估算 Token。
- 检查适配器明确返回的元数据和 Agent 自报内容的区别。只处理最终答复中的独立报告，排除工具、思考和代码示例。未报告的项统一显示“未提供”。
- Web 按运行所属群鉴权，桌面检查引导群的访问状态。验证重启后仍可查询，双布局按需查看，切群后不会展示先前任务的迟到响应。

## B10 运行控制

- 用受控时间验证 5 分钟静默提醒、避免重复提醒、继续等待重置和新输出重置。停止后旧的输出不得覆盖终态，保留后台工作流的硬超时。
- 本地测试进程及回环服务验证中断和取消。真实数据库检查暂停、重启、关联恢复、追加指令的顺序与归属。两套布局验证确认、取消和权限。
- 保留历史并明确中断影响。对不支持进程内挂起的工具，恢复创建新运行，不能回滚工具已产生的文件修改。

## B08～B09 失败待决和等待队列

- 普通项目任务失败，保留历史并在群内暂停。重启和继续发送均不自动放行。重试、补充指令、更换执行者、跳过和终止各自验证。
- 手动插队不抢占，优先于返工。暂停时仅单独放行插队项。插队失败产生独立待决项。终止本次需求时保留独立需求。验证等待项修改、取消、拖动排序和清空。
- 创建者、平台管理员可管理全群。普通人仅能处理自己发起的任务。重排、插队和清空由管理者执行。通过真实数据库和 Web 授权校验，界面覆盖两套布局。

## A2A 交接及委派汇总 B07、B04

- 使用真实群、任务、运行事件和消息。只由宿主根据已完成任务确认发送人、目标群及接收者。对缺少交接、主动表示无需交接、字段不完整和伪造跨群来源分别断言。
- 同条多 @ 或连续独立消息不靠共享历史交换执行结果。交接绑定一次，重启不重复消费，接收交接的 CLI 不复用或覆盖常规会话。
- 显式委派不因正文、代码、思考、审查请求或同名短前缀误派。同条消息已选中的 Agent 不重复派发。子任务通过后只建一次管理员汇总。两套工作台验证卡片可读性和缺失提示。

## 派发、排队和上下文 B04～B06

- 临时 SQLite 库验证无 @ 走默认执行者、单个 @ 精确派发、多次 @ 去重保序，同毫秒入队依旧串行。不同群共享目录时可以并行。调度及消息持久化使用真实代码，只有外部执行者用 Mock 替换。
- 手工选定的项目成员在重启后保持原样，禁止初始化脚本擅自补加 CLI。
- 切群加载期间不可发送，旧群的迟到响应不得覆盖新群。原生验证所有测试群执行者先切换到 Mock，发送前核对当前群。
- Linux 包内运行 `web-smoke.mjs`。以相反次序添加两个同名前缀的 Mock，多次提及后核对队列、完成与启动时间、回复归属和重启持久化。两套桌面布局验证去重、取消引用和发送后清除引用，窄屏检查触控尺寸。
- 同条多 @ 与连续独立消息只共享用户原文。不得经近期群历史、会话续接或摘要自动带入其他执行结果。引用回复和主动委派保留关联，跨对话接收结果需结构化交接。
- 普通任务失败暂停期间可以接受新消息。插队任务单独成功后不得自动重试失败任务或放行原队列。决策入口与恢复语义在 B08～B09 验证。

## 项目群创建 B03

覆盖 BR-026～033。临时目录与 SQLite 验证已存在的绝对路径、同路径多群、空团队拒绝、首位管理员、事务回滚和零自动任务。受控桌面前端验证两套布局的手选和模板选择。Web 侧验证管理员权限、参数校验及普通聊天群独立创建。执行层不读取真实凭据或运行外部 Agent。

<a id="desktop-first-run"></a>

## 桌面首次启动

同一变更先验证原行为不能满足场景，修复后把通过的测试保留在门禁中。当前覆盖账号、环境自检、安装和配置，后续再接入动态引导群及项目群。

| 路径 | 可观察结果 | 验证边界 |
| --- | --- | --- |
| 新桌面数据目录 | 先创建管理员，无跳过入口。用户名由用户填写，密码沿用已有引导密码校验。 | Rust 临时 SQLite 库，验证无明文密码、身份复用、重复提交及失败回滚 |
| 管理员创建成功 | 自动检查本机 CLI 及运行环境。可以重新检测、完成或跳过，未完成时重启仍在自检。 | Rust 验证进度持久化，浏览器以受控 IPC 响应验证桌面界面及调用顺序 |
| 缺少 CLI 或尚未登录 | 用户可单独安装缺少的工具，安装后重新检测。原生登录需用户操作，检测到命令不代表已登录。 | Chromium 模拟安装失败、重试和复制命令，门禁不访问真实账户或安装软件 |
| 本地面板配置 | 仅 Codex 和 API Key 型 ChatBot。预览可取消，确认后写入加密密钥，不修改 CLI 目录。 | Rust 临时库验证范围、回滚与重启，浏览器检查确认顺序 |
| 引导群与空工作台 | 可用 CLI 需要本机有命令且用户确认登录或 Codex 已配面板密钥。无可用成员时可继续配置。仅 ChatBot 可入群，不能建项目。 | 受控检测、临时库验证成员与权限，浏览器验证登录确认和空态恢复 |
| 已完成或旧版数据库 | 自动进入原工作台，不重复创建，不修改历史。 | 重开同一数据库并对照原身份及历史记录 |
| 网页 | 沿用独立管理员引导及鉴权，网页无法调用桌面初始化命令。 | 真实 Web API 与解包后的 Chromium 冒烟，Web 登录不作为桌面启动证据 |

新桌面向导里，Codex 只有原生登录确认时使用 CLI 自己的认证。配置新密钥时，优先保留已有成员地址或 `OHMYWORKPANEL_CODEX_BASE_URL` 指定的地址，缺省为 `https://api.openai.com/v1`。预览显示实际地址，确认后将其与密钥绑定。导入文件不能指定接收密钥的地址。OpenCode Go ChatBot 可单独配置，连接失败不会自动改用其他服务。旧桌面及 Web 的代理行为不变。参见 [Codex 提供商配置](https://developers.openai.com/codex/config-advanced/)和 [Responses 接口](https://developers.openai.com/api/reference/resources/responses/methods/create)。

面板导入接受 1 MiB 以内、`schemaVersion: 1` 的 JSON。识别 `codex` 及 `agents[]` 下的 `codex`、`chatbot-deepseek`、`chatbot-opencode-go`，仅应用 `model` 和 `apiKey`。同一对象的冲突值要求用户先取舍。预览令牌只能使用一次。既不导入第三方服务地址，也不写入用户的 CLI 文件。

本地执行 `pnpm run build` 后运行 `node scripts/ci/desktop-startup.mjs`，需要安装与锁文件一致的 Chromium。CI 在 Linux 打包任务中使用桌面构建产物验证这一流程，再构建 Web 版本。

桌面进度按本地数据库保存，跳过仅适用于环境步骤。此流程不提供每次启动的本地密码锁，也不把浏览器中的 IPC 替身视为原生安装包验证。

## 历史基线（2026-08-05 复核）

| 层 | 工具 | 现状（门禁实测） |
|---|---|---|
| 前端单测 | Vitest | **15** 文件 / **53** 用例（见下表；含 queueCounts） |
| Rust 单测 | `cargo test --lib` | **58** 用例（adapters/a2a/db/extensions/memory/metrics/…） |
| 集成测 | 规划中 | Web API / 全链路 mock run（Phase 2）— **仍未落地** |
| E2E | 规划中 | Playwright 对 canary（Phase 3）；本机偶发手工用 headless shell，**未进门禁** |
| 适配器 smoke | `scripts/smoke-adapters.ps1` | 尽力、不阻塞交付 |
| 发布脚本 | canary announce / promote 门禁 | 行为靠脚本+清单；无自动化契约测 |
| CI | 当时仅本机 canary 门禁 | 现已由 GitHub Actions 补充 |
| 产品内 Ops | 项目视图「质量与发布」 | `POST /api/ops/test-gate` / `deploy-canary`；Promote 不进 UI |

### 前端 Vitest 清单（门禁）

| 文件 | 覆盖重点 | 是否仍贴合代码 |
|---|---|---|
| `mentions.test.ts` | @ 解析、长名优先 | ✅ |
| `messageContent.test.ts` | parts / legacy / 列表投影 | ✅ |
| `messageHistory.test.ts` | 热窗合并、上滑加载 | ✅ |
| `realtimeWs.test.ts` | heartbeat 忽略、`ws_reconnected` resync、退避 | ✅ 基本；未断言 `run_heartbeat` / link pubsub |
| `releasingState.test.ts` | 60s 窗口、**30s 静默横幅** | ✅（2026-08-05 已改） |
| `heartbeatPolicy.test.ts` | Auto 聚焦/后台/内存降档 | ✅ |
| `extensions.test.ts` | PanelLive entry / 同源 baseUrl / 缺 tabs 容错 | ✅ |
| `memberForm.test.ts` | chatbot 槽位、加入已有用户 | ✅ |
| `authSession.test.ts` | 发送者成员解析 | ✅ |
| `agentModels.test.ts` | 模型目录（含 cursor grok **4.6**/4.5、kimi） | ✅ |
| `sendKey` / `chatUi` / `markdownLite` / `roadmapUi` | 发送键、折叠、MD、路线图 UI 纯函数 | ✅ |
| `queueCounts.test.ts` | 同 Agent running/queued 聚合、忙闲文案、展开列表排序 | ✅（2026-08-05） |

**结论（前端用例）**：无发现「断言错误实现」的过时用例；`docs` 旧基线（只写 mentions/messageContent）**已过时**，以本表为准。

### Rust `#[cfg(test)]` 清单（门禁）

| 模块 | 覆盖重点 | 是否仍贴合 |
|---|---|---|
| `adapters::*` / `parse` / `model_catalog` | build_args、Cursor 候选、JSONL、**各适配器 final 文本契约**、Cursor `--list-models` 解析 | ✅ |
| `a2a` | Live skills、禁 PCM | ✅ |
| `extensions` | manifest、enable、proxy path sanitize | ✅ |
| `db` | interrupted runs、joinable user、seed `is_system`、scoped user | ✅ |
| `memory` | 群内锁定 + **种子群跨 workspace** | ✅ |
| `metrics` | classify + latest 缓存 | ✅ 未锁 `PERF_SAMPLE_SECS=20` |
| `scheduler` | 同 Agent 串行、announcement | ✅ 无 `run_heartbeat` / seq 单测 |
| `context_seams` | 空 section 省略、epitaph Active 解析、路径不逃逸、ledger 无正文 | ✅ |
| `fs_browse` / `orchestrator` / `auth` / `codex_proxy` | 路径、编排、JWT、shim | ✅ |

**结论（Rust 用例）**：现有断言未与当前行为冲突；缺口主要在「新能力无测」，不是「旧测撒谎」。

## 测试金字塔（历史规划）

```text
        ┌─────────────┐
        │  手工 / 冒烟 │  canary 登录 + mock @；§F 前端壳；真 CLI 可选
        ├─────────────┤
        │ 集成 (少)    │  Web auth+API、scheduler+mock 执行（Phase 2，未做）
        ├─────────────┤
        │ 单测 (多)    │  Rust 纯逻辑 + Vitest 纯函数  ← 门禁必须绿
        └─────────────┘
```

新增纯函数优先同目录 `*.test.ts` / `#[cfg(test)]`，不引入重型 UI 测试库（除非 Phase 2 明确需要）。  
**已知例外**：React hooks 顺序（login→ready / #310）目前靠代码注释 + 手工/Playwright 冒烟，门禁无 RTL 用例。

## 覆盖矩阵（优先级 · 2026-08-05）

| ID | 风险点 | 层 | 状态 |
|---|---|---|---|
| R1 | 同 Agent 并行抢跑 | L1 `plan_queued_starts` | ✅ |
| R1b | 成员栏排队数可见/串计数 | L1 `queueCounts` | ✅ |
| R2 | parts / legacy content 破坏 | L1 message_content 双侧 | ✅ |
| R3 | Cursor `--resume` / session 清空重试 | L1 parse + adapter args | 部分；契约测 Phase 2 |
| R4 | workspace_path=`/` 拒跑 | L1/L2 | Phase 2 |
| R5 | JWT / 登录失败放开 API | L1 auth | L1 ✅；L2 Web 未做 |
| R6 | promote 覆盖生产 DB | 脚本+清单 | 非单测 |
| R7 | 生产读 workspace `dist` | systemd / epitaph | 运维约束 |
| R8 | 适配器 CLI 参数漂移 | L1 快照 + smoke | 部分 |
| R8b | Agent 回显≠预期（OpenClaw stderr / 原始信封） | L1 `resolve_adapter_final_text` + parse 契约 | ✅（2026-08-10） |
| R9 | 种子群 `is_system` / 跨 workspace | L1 db + memory | ✅ |
| R10 | PanelLive 同源 proxy / A2A 禁 PCM | L1 extensions + a2a | ✅；proxy HTTP 集成未做 |
| R11 | 发布断连 60s + **30s 静默横幅** | L1 releasingState | ✅；stub 探活/时序未测 |
| R12 | run_heartbeat / 设置心跳 | L1 heartbeatPolicy | 前端 ✅；后端 emit 未测 |
| R13 | metrics 20s + `/api/metrics/latest` | L1 metrics | 部分；路由集成未做 |
| R14 | React #310（hooks after early return） | 手工 / 未来 RTL | **缺口** |
| R15 | promote stop→start 中断留 dead | 清单+经验 | 非单测（2026-08-05 已踩） |
| R16 | 发版砍 running Agent | L1 drain + 启动 requeue + drain-wait 脚本 | ✅（2026-08-15） |

## 门禁：绑 `deploy-canary.sh`

```text
deploy-canary.sh
  │
  ├─ scripts/test-gate.sh     ← 失败则中止，不构建、不重启 canary
  │    ├─ pnpm exec vitest run --pool=forks --maxWorkers=1
  │    └─ cargo test --no-default-features --lib
  ├─ pnpm build:web
  ├─ cargo build --release ...
  └─ 安装到 canary 槽 + systemctl restart canary
```

| 项 | 约定 |
|---|---|
| 入口 | [`scripts/test-gate.sh`](../scripts/test-gate.sh) |
| 调用点 | [`scripts/deploy-canary.sh`](../scripts/deploy-canary.sh) 构建之前 |
| 跳过 | 门禁没有环境变量跳过入口 |
| `BUILD=skip` | **仍跑门禁** |
| 本地等价 | `pnpm run test:gate` |

`promote-canary.sh` / `freeze-prod.sh` **不**重复跑完整编译测；晋升前做 HTTP 冒烟，且 **promote 全程勿中断**（见 `docs/release-checklist.md`）。

灰度推包后另跑：`./scripts/canary-announce-a2a.sh`（流程约定，非门禁）。

## 命令速查

```bash
pnpm test
cd src-tauri && CARGO_BUILD_JOBS=1 cargo test --no-default-features --lib
./scripts/test-gate.sh   # 或 pnpm run test:gate
./scripts/deploy-canary.sh
```

## 内存与并发

- canary 构建：`CARGO_BUILD_JOBS=1`、`NODE_OPTIONS=--max-old-space-size=1024`（deploy 脚本）
- `test-gate.sh`：Vitest 用 `max-old-space-size=768`；Rust 先用同一组参数加 `--no-run` 编译，再在子 shell 下设置 `ulimit -v 1800000` 并运行全部单测。编译器沿用宿主资源限制。该虚拟地址空间上限曾在 [PR #47](https://github.com/linlisWorkTeam/ohMyWorkPanel/actions/runs/49016123662/job/150766541915) 导致 LLVM 编译测试时内存不足。
- 禁止在门禁里拉起全量并行大型套件

## 目录与命名

| 类型 | 位置 |
|---|---|
| 前端单测 | `src/**/*.test.ts` |
| Rust 单测 | 同模块 `#[cfg(test)]` |
| Rust 集成（未来） | `src-tauri/tests/*.rs` |
| 策略本文 | `docs/testing-strategy.md` |
| 门禁脚本 | `scripts/test-gate.sh` |

## 分期路线（历史规划）

| 阶段 | 内容 | 完成定义 |
|---|---|---|
| **Phase 1** | 策略 + `test-gate` + canary 绑定 + 核心 L1 | ✅ 门禁绿；deploy 失败会阻断 |
| **Phase 2** | Web API 集成、mock 全链路、`/` workspace 拒跑、session 契约、health/metrics 路由 | 关键路径有集成断言 |
| **Phase 3** | 可选 Playwright canary E2E（登录白屏/#310、releasing 30s 静默） | UI 回归可自动捕 |

## 早期补测建议（历史规划）

1. **高**：`metrics::PERF_SAMPLE_SECS == 20` 常量锁；`ChatEvent` emit 带 `seq` 的纯函数/单测。  
2. **高**：Phase 2 最小集成：`GET /api/health`（无鉴权）+ `GET /api/metrics/latest`（鉴权）。  
3. **中**：Playwright canary：登录后 `#root` 非空（防 #310）；断 WS 前 30s 无横幅文案。  
4. **低**：`canary-announce-a2a.sh` dry-run（mock HTTP）。  
5. **中**：CLI 适配器 Manifest P0（未知 id、拒绝 `sh -c`、`{prompt}` 独立 argv）——规格 `specs/2026-08-21-cli-adapter-manifest.md` §8；实现时进门禁。

## Do not regress（测试也要守）

- 不改 `tauri::command` 签名；`ChatEvent` 仅加可选字段
- promote 永不覆盖生产 DB；promote 勿在 stop/start 间中断
- 生产不读 workspace `dist/`
- 同 Agent 串行语义
- 门禁与测试不得依赖或写入生产数据目录
- 重连横幅：60s 窗口内 **前 30s 静默**
