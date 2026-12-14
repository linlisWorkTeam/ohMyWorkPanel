# 业务回归索引

[三条用户路径](README.md) · [规则决策](decisions.md) · [测试策略](../../testing-strategy.md)

按编号回到原始要求。每行说明要复核的行为及验证范围。表中不记录提交的通过状态。R 对应 Rust 单测，W 对应 Windows 专用 Rust 单测，V 对应 Vitest。点击编号打开测试文件，悬停查看用例全名。具名脚本需要按测试策略单独执行。标有“核查”的链接需要人工检查。

在仓库根目录输入规则编号，查看完整用例名与脚本位置。第二条命令读取本次完整门禁输出，核对本机适用的具名用例。脚本和人工检查仍须单独取证。

```sh
node scripts/ci/business-index.mjs BR-353
pnpm run test:gate && node scripts/ci/business-index.mjs --verify
```

索引自检用 `pnpm exec vitest run scripts/ci/business-index.test.mjs`。核对命令只读取当前提交在本机的门禁输出。它核对完整测试名、前端文件和测试状态，不能证明运行后工作树未被修改。运行时工作树有未提交内容会显示 `dirtyAtRun`。未列入索引的忽略项另见 `suiteIgnored`。Linux 隔离测试使用[专用脚本](../../../scripts/ci/run-isolation.sh)单独运行，核对命令不替代这些测试。Windows 专用用例在其他系统单列。[Windows 打包检查](../../../scripts/ci/windows-update.mjs)会在生成安装器前单独执行这些用例。

## [B01 桌面端首次启动](01-entry.md#b01)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-001](01-entry.md#br-001) | 分别检查 Windows 和 Linux 的打包、启动与重开。安装器和真实桌面环境另验。 | [原生启动](../../../scripts/ci/native-entry.mjs) · [Linux 归档](../../../scripts/ci/linux-desktop.mjs) · [Windows 专项](../../../scripts/ci/native-windows.py) |
| [BR-002](01-entry.md#br-002) | 仅新库强制创建，校验失败回滚，旧库与网页隔离。 | [R001] · [R002] · [R003] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-003](01-entry.md#br-003) | 首次创建直接进入环境向导，重启恢复。 | [R004] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-004](01-entry.md#br-004) | 检测结果接入向导并过滤未确认工具。未逐个安装五种工具。 | [R005] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [核查 desktop.rs](../../../src-tauri/src/commands/desktop.rs) |
| [BR-005](01-entry.md#br-005) | 完成配置后先结束向导再进入引导群。 | [R006] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-006](01-entry.md#br-006) | ChatBot 提及可以发出。未调用真实模型。 | [R007] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-007](01-entry.md#br-007) | 自动检测，安装成功触发复检。 | [R004] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [核查 desktop.rs](../../../src-tauri/src/commands/desktop.rs) |
| [BR-008](01-entry.md#br-008) | 缺失工具显示安装，失败可重试。未在宿主实际安装。 | [桌面](../../../scripts/ci/desktop-startup.mjs) · [核查 desktop.rs](../../../src-tauri/src/commands/desktop.rs) |
| [BR-009](01-entry.md#br-009) | 复制登录命令并人工确认，可撤销。不验证提供商登录。 | [R006] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-010](01-entry.md#br-010) | 预览发送地址，密钥不回显，单次确认后保存。 | [R008] · [R009] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-011](01-entry.md#br-011) | 错误输入不落盘，有效导入预览确认，范围限制。 | [R010] · [R009] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-012](01-entry.md#br-012) | 检测、安装、登录提示、密钥表单与导入预览分别跳过。 | [R011] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-013](01-entry.md#br-013) | 无可用成员显示空工作台，不读取默认群。 | [R012] · [R013] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B02 默认引导群](01-entry.md#b02)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-014](01-entry.md#br-014) | 欢迎和协作示例，不自动派发。 | [R006] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-015](01-entry.md#br-015) | 仅纳入可用成员，核对重新配置与重启。 | [R014] · [R007] · [R006] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-016](01-entry.md#br-016) | ChatBot 不能开启项目群。服务端复核。 | [R015] · [R016] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-017](01-entry.md#br-017) | 未配置时禁入默认群且无建群入口。 | [R015] · [R012] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-018](01-entry.md#br-018) | 欢迎消息唯一，失败整体回滚。 | [R017] · [R006] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-019](01-entry.md#br-019) | 向真实成员填入问候草稿，保留已有内容。 | [R007] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-020](01-entry.md#br-020) | 两种演示均可切换，核对角色与汇总说明。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-021](01-entry.md#br-021) | 引导进入正式项目表单。 | [R016] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-022](01-entry.md#br-022) | 在预览与执行阶段均拒绝删除。 | [R018] |
| [BR-023](01-entry.md#br-023) | 在预览与执行阶段均拒绝归档。 | [R018] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-024](01-entry.md#br-024) | 拒绝管理员变更、停用、清除及邀请，重开数据不变。 | [R018] · [R019] · [R006] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-025](01-entry.md#br-025) | 空工作区，CLI 临时目录退出清理，聊天不带仓库上下文。 | [R018] · [R020] · [R021] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B03 创建项目群](01-entry.md#b03)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-026](01-entry.md#br-026) | 无效目录清空已选项，后端拒绝，创建失败不留半成品。 | [R022] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-027](01-entry.md#br-027) | 两个群共用一个真实临时目录，重开后各群团队保持独立。 | [R023] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-028](01-entry.md#br-028) | 手动选择，重开只保留指定团队。 | [R024] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-029](01-entry.md#br-029) | 一键全员模板按可用角色应用，可调整管理员。 | [R025] · [R005] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-030](01-entry.md#br-030) | 空团队被拒绝，项目管理员属于该团队。 | [R022] · [R023] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-031](01-entry.md#br-031) | 默认首位，手动改选后以新顺序提交。 | [R023] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-032](01-entry.md#br-032) | 建群后无自动发送。 | [R023] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-033](01-entry.md#br-033) | 重开确认无消息且无任务。 | [R023] |

## [B04 需求接收与派发](01-entry.md#b04)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-034](01-entry.md#br-034) | 无提及按管理员派发，真人提及不会触发默认派发。 | [R026] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-035](01-entry.md#br-035) | 指定单个成员、同名替换保护、过期编号拒绝。补测较长昵称覆盖原文，编辑前后零派发。 | [R026] · [R027] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [member-availability](../../../scripts/ci/member-availability.mjs) |
| [BR-036](01-entry.md#br-036) | 明确提及按首次出现顺序去重，过期批次整条回滚。 | [R026] · [R028] · [R027] · [R029] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [member-availability](../../../scripts/ci/member-availability.mjs) |
| [BR-037](01-entry.md#br-037) | 同群两个领取者仅一个成功，运行中阻止下一项。 | [R030] · [R031] |
| [BR-038](01-entry.md#br-038) | 管理员自主选择是否拆分。模型实际判断品质不纳入门禁。 | [R032] · [核查 conversation.rs](../../../src-tauri/src/groups/conversation.rs) |
| [BR-039](01-entry.md#br-039) | 委派失败回滚，重试后单次汇总。 | [R033] · [R032] |

## [B05 群内队列与上下文](01-entry.md#b05)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-040](01-entry.md#br-040) | 同群不同执行者与并发领取，只能启动一次并创建一条输出。 | [R030] · [R031] |
| [BR-041](01-entry.md#br-041) | 并列时间和倒序编号仍按入队顺序。领取失败保留原队首。 | [R034] · [R029] |
| [BR-042](01-entry.md#br-042) | 同时领取两个不同群的任务，验证数据库占用边界。 | [R035] |
| [BR-043](01-entry.md#br-043) | 共享同一工作目录，验证群间互不阻塞。未让真实模型并发改同一文件。 | [R035] |
| [BR-044](01-entry.md#br-044) | 失败暂停，插队成功后原失败继续待决。 | [R036] · [R037] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-045](01-entry.md#br-045) | 核对用户原文、引用和委派的可见回复。引用不携带隐藏通道。 | [R038] · [R039] · [R040] |
| [BR-046](01-entry.md#br-046) | 隔离独立任务、旧摘要和会话标识，未测真实供应商的服务端缓存。 | [R038] · [R041] · [R042] |
| [BR-047](01-entry.md#br-047) | 验证一次绑定、跨群和跨版本隔离，重试后独立请求不会误收。 | [R043] · [R044] · [R045] · [R046] |

## [B06 对话边界](01-entry.md#b06)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-048](01-entry.md#br-048) | 同条多次提及，执行者只获得指定交接，缺失时不混入原始回复。 | [R047] · [R046] · [R048] |
| [BR-049](01-entry.md#br-049) | 验证旧消息、独立请求、接收者重试与引用样例的边界。 | [R038] · [R049] · [R050] |
| [BR-050](01-entry.md#br-050) | 仅完整引用行建立显式关联。排除隐藏、未来和未完成的回复。 | [R039] · [R051] · [R052] · [R050] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-051](01-entry.md#br-051) | 只带入被委派的可见上游结果，委派失败允许换人后汇总。 | [R039] · [R053] · [R054] |
| [BR-052](01-entry.md#br-052) | 普通文本、代码示例、重复指令及不完整字段不传递结果。 | [R055] · [R056] · [R043] |
| [BR-053](01-entry.md#br-053) | 通过宿主生成和验证的群内 A2A 信封、回执关联。未测跨主机传输。 | [R043] · [R044] · [R057] |

## [B07 A2A 交接](01-entry.md#b07)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-054](01-entry.md#br-054) | 发送者主动决定，宿主按条件自动传递，无需额外发起任务。 | [R047] · [R056] · [R048] |
| [BR-055](01-entry.md#br-055) | 注入受控最终输出，验证解析、绑定和卡片来源。未评估模型遵循指令的比例。 | [R047] · [R043] |
| [BR-056](01-entry.md#br-056) | 核对七个字段的展示、空白与缺项拒绝，无适用内容可填无。 | [R043] · [R056] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-057](01-entry.md#br-057) | 真实领取后检查执行输入，覆盖重开数据库、重试、换人及无效链路。 | [R047] · [R046] · [R057] |
| [BR-058](01-entry.md#br-058) | 缺失、拒绝和无效三种原因分开，提示中无原始字段。 | [R056] · [R048] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-059](01-entry.md#br-059) | 三类警告下均可实际领取、完成，既不泄漏上游内容也不额外派发。 | [R048] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-060](01-entry.md#br-060) | 群聊核对来源、接收者、展开和窄屏可读性。 | [R047] · [R043] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B08 普通任务失败](02-queue.md#b08)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-061](02-queue.md#br-061) | 普通失败及插队失败分别等待处理，另一需求仍保留。 | [R036] · [R058] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-062](02-queue.md#br-062) | 重试产生新记录，Web 核对持久化与权限。 | [R059] · [R060] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-063](02-queue.md#br-063) | 补充内容与引用均保留，决策写入失败时整体回滚。 | [R059] · [R061] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-064](02-queue.md#br-064) | 换人校验可用性，委派和普通任务均覆盖。 | [R062] · [R054] · [R046] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-065](02-queue.md#br-065) | 跳过一项后其余失败仍须处理。 | [R063] · [R058] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-066](02-queue.md#br-066) | 由子委派终止时只取消同一需求的关联工作。 | [R064] · [R058] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-067](02-queue.md#br-067) | 暂停期间可以发送新消息。 | [R036] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-068](02-queue.md#br-068) | 新增任务进入等待队列，不会自行解除暂停。 | [R036] · [R063] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-069](02-queue.md#br-069) | 验证插队操作及管理权限，窄屏核对触控尺寸。 | [R037] · [R065] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-070](02-queue.md#br-070) | 失败、插队失败和中断记录在重启后仍待决。 | [R036] · [R066] · [R067] |

## [B09 队列调整](02-queue.md#b09)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-071](02-queue.md#br-071) | 手动插队优先于自动返工，已占用时仍禁止第二次领取。 | [R068] · [R030] · [R063] |
| [BR-072](02-queue.md#br-072) | 验证插队后的队首和重启顺序。 | [R069] · [R068] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-073](02-queue.md#br-073) | 暂停时只放行插队项。 | [R037] · [R067] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-074](02-queue.md#br-074) | 成功不释放失败，失败后两项分别待决。 | [R037] · [R058] |
| [BR-075](02-queue.md#br-075) | 经典布局实拖，窄屏验证上移下移。实体触摸拖动待验。 | [R070] · [R069] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-076](02-queue.md#br-076) | 单项取消保留其他等待项，普通成员不能越权取消。 | [R068] · [R071] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-077](02-queue.md#br-077) | 只改目标任务，保留引用关系并避免重新注入旧指令。 | [R072] · [R073] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-078](02-queue.md#br-078) | 清空需要确认，不误清后台任务。 | [R070] · [R065] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B10 运行控制](02-queue.md#b10)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-079](02-queue.md#br-079) | 验证停止操作、执行器退出前不得再启动和迟到输出。未测各第三方进程响应时间。 | [R074] · [R075] · [R076] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-080](02-queue.md#br-080) | 确认中断，关联新尝试并带原指令和已产生输出。更换人员不继承原输出。 | [R077] · [R076] · [R078] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-081](02-queue.md#br-081) | 追加记录可见，本轮结束再执行，不抢占运行中的任务。 | [R079] · [R078] · [R080] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-082](02-queue.md#br-082) | 运行中展开查看工具日志，限制结束后读取，防止迟到输出覆盖状态。 | [R081] · [R076] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-083](02-queue.md#br-083) | 用户停止待决，并校验发起者权限。 | [R074] · [R082] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-084](02-queue.md#br-084) | 非正常退出后重新打开库，保留中断任务及部分输出。 | [R083] · [R066] · [R084] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-085](02-queue.md#br-085) | 恢复后不自动重复执行，区分等待中和已启动任务。 | [R066] · [R084] · [R085] |
| [BR-086](02-queue.md#br-086) | 用户明确恢复时生成新尝试，换人不泄漏原结果。 | [R077] · [R078] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-087](02-queue.md#br-087) | 以受控时间精确验证五分钟阈值前后，心跳不替代新输出。 | [R086] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-088](02-queue.md#br-088) | 继续等待后重新计时，过期选择无效，支持主动停止。 | [R086] · [R074] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B11 任务完成与返工](02-queue.md#b11)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-089](02-queue.md#br-089) | 无审查指令的普通输出完成，不因普通提及或思考内容触发审查。 | [R087] · [R047] |
| [BR-090](02-queue.md#br-090) | 无审查要求时无需用户确认即可执行后续任务。 | [R047] · [R079] |
| [BR-091](02-queue.md#br-091) | 指定另一人审查，只派发一次，审查人不可用或自审时需人工决定。 | [R088] · [R089] · [R090] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-092](02-queue.md#br-092) | 证据与运行绑定，区分工具实测和模型自述。缺失显示未提供，不扫描共享目录推断归属。 | [R091] · [R092] · [R093] · [R094] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-093](02-queue.md#br-093) | 原任务关联及首轮交付链接，返工任务使用原执行者。 | [R095] · [R096] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-094](02-queue.md#br-094) | 保留原上下文、意见与追加顺序，不带隐藏内容或重复输出。 | [R095] · [R097] · [R096] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-095](02-queue.md#br-095) | 重试独立存储且关联历史，交接展示实际成功消息。 | [R094] · [R077] · [R046] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B12 自动审查](02-queue.md#b12)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-096](02-queue.md#br-096) | 审查条件按任务领取时的配置判断。 | [R098] · [R099] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-097](02-queue.md#br-097) | 全量、执行者、关键词可配置。匹配顺序确定，失效审查人转人工。 | [R098] · [R090] · [R099] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-098](02-queue.md#br-098) | 核对管理员决策、管理员变化和人工决定优先。未验证真实模型决策准确率。 | [R095] · [R100] · [R101] · [R102] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-099](02-queue.md#br-099) | 逐轮计数，首次交付之外恰好允许三次返工。 | [R095] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-100](02-queue.md#br-100) | 达到上限后保留人工决定，未批准不释放委派。 | [R095] · [R103] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B13 项目群规则](02-queue.md#b13)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-101](02-queue.md#br-101) | 群创建者权限在结构化及旧接口生效，平台管理员身份不替代创建者。 | [R104] · [R105] · [R106] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-102](02-queue.md#br-102) | 规则写入要求真实创建者身份。未向第三方 Agent 开放身份模拟。 | [R104] · [R106] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-103](02-queue.md#br-103) | 公告、冲突关键词及结构化审查一起保存，失败回滚。 | [R098] · [R107] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-104](02-queue.md#br-104) | 核对项目任务、ChatBot 及续接的规则注入。特殊隔离流程需按各自产物另验。 | [R099] · [R108] · [R109] |
| [BR-105](02-queue.md#br-105) | 确认规则注入及结构化约束生效，自然语言是否被模型完全遵守无法由离线测试保证。 | [R110] · [R099] · [R098] |
| [BR-106](02-queue.md#br-106) | 群配置独立保存，接口校验成员范围。 | [R111] · [R106] |
| [BR-107](02-queue.md#br-107) | 同路径不同群独立，旧文件完全匹配才备份停用，自定义和硬链接保留。 | [R111] · [R112] · [R113] · [R114] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B14 规则冲突与生效时点](02-queue.md#b14)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-108](02-queue.md#br-108) | 冲突在领取前阻断，发起人可改写或取消，创建者单次放行有时效。 | [R110] · [R115] · [R116] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-109](02-queue.md#br-109) | 验证结构化匹配和自审保护，模型对自然语言的判断无法替代结构化审查。 | [R098] · [R099] · [R090] |
| [BR-110](02-queue.md#br-110) | 已领取的任务保留原规则，新领取使用更新后的规则，返工保留原审查要求。 | [R117] · [R099] · [R096] |
| [BR-111](02-queue.md#br-111) | 此条未要求可回滚的历史管理。核对运行快照保留，未新增回滚入口。 | [R117] · [R098] |
| [BR-112](02-queue.md#br-112) | 返工优先于普通等待，手动插队优先于返工，当前任务结束前不另起执行。 | [R118] · [R068] · [R063] · [R075] |

## [B15 版本归属](03-delivery.md#b15)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-113](03-delivery.md#br-113) | 创建者与平台管理员按身份授权，创建与导入并发只允许一次。 | [R119] · [R120] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-114](03-delivery.md#br-114) | 管理员建议须有有效来源，发布后有权限的人才能采用，过期及归属不明的建议不可用。 | [R121] · [R122] · [R123] · [R124] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-115](03-delivery.md#br-115) | 新项目与旧项目初始化一次，已有发布历史不再补建。 | [R125] · [R126] · [R127] |
| [BR-116](03-delivery.md#br-116) | 普通需求和衍生任务持久绑定，关联异常不显示猜测版本，写入失败整条回滚。 | [R128] · [R129] · [R130] |
| [BR-117](03-delivery.md#br-117) | 缺陷、临时需求与正式工作同样入版，暂停或重启不改归属。 | [R128] · [R130] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-118](03-delivery.md#br-118) | 并发创建和多个遗留候选需明确选择，其他候选转只读，失败不半更新。 | [R131] · [R132] · [R120] · [R133] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-119](03-delivery.md#br-119) | 分支、标签和提交引用，预览后移动需重查，保存后跟随固定提交。 | [R134] · [R135] · [R136] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-120](03-delivery.md#br-120) | 没有 Git 时允许面板版本操作，Web 不回退到宿主仓库。 | [R137] · [R138] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-121](03-delivery.md#br-121) | 在无 Git 依赖的项目中批准、规划、执行和验收 Wave。 | [R139] · [R140] · [R141] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B16 需求澄清](03-delivery.md#b16)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-122](03-delivery.md#br-122) | 仅允许合格的管理员响应触发澄清，支持手动开始。模型是否选择追问不作概率保证。 | [R142] · [R143] · [R144] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-123](03-delivery.md#br-123) | 多轮澄清绑定发起人和此前各轮来源，重启可恢复，失效后不能继续导入。 | [R145] · [R146] · [R147] · [R148] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-124](03-delivery.md#br-124) | 通过审核的管理员最终回复提供初稿，普通正文或冲突归属不能替代。 | [R149] · [R150] · [R148] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-125](03-delivery.md#br-125) | 用户选择采用或保留，取消和过期初稿不能再审核。 | [R145] · [R151] · [R148] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-126](03-delivery.md#br-126) | 规划状态、Wave 行和命令本身不代表批准。已批准的旧版本保持兼容。 | [R152] · [R153] · [R154] · [R139] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B17 Wave 执行](03-delivery.md#b17)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-127](03-delivery.md#br-127) | 依据上一轮已验收状态迭代，拒绝后只规划剩余工作，连续轮数有上限。 | [R155] · [R156] · [R157] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-128](03-delivery.md#br-128) | 校验管理员身份、授权世代和唯一版本。失效后暂停。 | [R158] · [R159] · [R160] · [R161] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-129](03-delivery.md#br-129) | 由计划生成执行任务，混合或无效计划不产生半批任务。 | [R162] · [R140] · [R163] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-130](03-delivery.md#br-130) | 同群顺序执行并等待审查，重启不重放完成项。 | [R140] · [R164] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-131](03-delivery.md#br-131) | 管理员验收，角色改变后不能冒用原角色推进。 | [R141] · [R165] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-132](03-delivery.md#br-132) | 已验收结果驱动下一轮，拒绝时保留已完成证据。 | [R140] · [R155] · [R156] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-133](03-delivery.md#br-133) | 执行期间编辑已批准路线图，保留执行位置与未保存输入。 | [R166] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-134](03-delivery.md#br-134) | 编辑不重置执行计划，但已有交付报告需要更新。 | [R166] · [R167] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B18 交付验收](03-delivery.md#b18)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-135](03-delivery.md#br-135) | Wave 未完成不可预验收，已完成后需整版预验收。 | [R168] · [R169] · [R170] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-136](03-delivery.md#br-136) | 终验要求有效身份和当前报告，退回及再审分别记录。 | [R171] · [R172] · [R173] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-137](03-delivery.md#br-137) | 自动汇总明确归属的交付，路线图变化令旧报告失效。 | [R174] · [R167] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-138](03-delivery.md#br-138) | 汇总需求、路线图、Wave、变更、交付物、测试、问题、风险、耗时与用量，标注缺项。归属有歧义时两版均不计入。 | [R174] · [R094] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-139](03-delivery.md#br-139) | 预验收不替代用户终验，过期报告不能放行。 | [R169] · [R171] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-140](03-delivery.md#br-140) | 用户再次确认发布，单独校验操作者与授权。 | [R171] · [R137] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-141](03-delivery.md#br-141) | 发布与重启不自动新建下一版。 | [R123] · [R127] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-142](03-delivery.md#br-142) | 支持手动创建与明确采纳建议。 | [R123] · [R120] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B19 版本切换](03-delivery.md#b19)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-143](03-delivery.md#br-143) | 无当前版本时提示并保留输入，纯成员间消息不被阻止。 | [R131] · [R175] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-144](03-delivery.md#br-144) | 只允许发起人确认发送，重启保留，并发确认只入队一次。 | [R176] · [R177] · [R178] · [R179] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-145](03-delivery.md#br-145) | 已发布版本及其 Wave、Git 关联锁定。后续归属异常也不解锁历史。 | [R180] · [R134] · [R181] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-146](03-delivery.md#br-146) | 继承来自同群已发布版本，首次发布或旧记录缺失不虚构内容。 | [R182] · [R183] · [R184] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-147](03-delivery.md#br-147) | 显式批准的结构化信息进入继承，失效来源与未批准的交接不进入。 | [R185] · [R186] · [R181] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-148](03-delivery.md#br-148) | 绑定后切换到 Git 发布，预览核对、发布、恢复核对同一提交号。 | [R187] · [R188] · [R189] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B20 Git 操作](03-delivery.md#b20)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-149](03-delivery.md#br-149) | 可选仅面板、暂存内容或手动选择整个目录快照。 | [R137] · [R188] · [R190] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-150](03-delivery.md#br-150) | 默认仅提交已暂存内容，预览后变化须重新确认。 | [R188] · [R191] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-151](03-delivery.md#br-151) | 受控工具支持状态、差异和日志，限定工作目录和执行身份。 | [R192] · [R193] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-152](03-delivery.md#br-152) | 创建分支或提交需此前获得对应工具授权。使用隔离本地仓库。 | [R194] · [R195] · [R188] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-153](03-delivery.md#br-153) | 推送和合并分别审批，旧授权不能复用。仅验证受控目标，不连接生产远端。 | [R196] · [R197] · [R198] · [R199] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-154](03-delivery.md#br-154) | 面板 Git 指令白名单拒绝自动强推、重置和删分支。不证明桌面外部 CLI 进程沙箱行为。 | [R200] · [R201] · [R202] |
| [BR-155](03-delivery.md#br-155) | 操作失败暂停，重试需要新决定。远端结果未知不自动重放。 | [R203] · [R204] · [R205] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-156](03-delivery.md#br-156) | 共享目录不要求专用分支或独立工作树。已登记的工作树可使用。 | [R206] · [R207] · [R208] |

## [B21 同目录多群](03-delivery.md#b21)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-157](03-delivery.md#br-157) | 两个群可并行工作，提交前重新核对。无法保证真实 Agent 在文件编辑中主动协调。 | [R191] · [R190] |
| [BR-158](03-delivery.md#br-158) | 无跨群工作区编辑锁，保留 Git 引用更新自身的原子性要求。 | [R206] · [R207] |
| [BR-159](03-delivery.md#br-159) | 用户选择整目录快照后可含其他群的改动，不移动当前分支或暂存区，排除面板私有状态。 | [R190] · [R209] · [R207] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-160](03-delivery.md#br-160) | 仅提供获准的会话摘要，不传递原始会话句柄或私聊。 | [R210] · [R211] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-161](03-delivery.md#br-161) | 经验和记忆按请求类别筛选并核对授权。 | [R210] · [R212] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-162](03-delivery.md#br-162) | 版本、路线图及功能任务标题和状态仅在授权范围内投影，排除未审结果。 | [R210] · [R213] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-163](03-delivery.md#br-163) | A2A 结构化请求和回执，错误信封或写入失败不能产生半张卡片。 | [R214] · [R215] · [R216] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B22 跨群协作](03-delivery.md#b22)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-164](03-delivery.md#br-164) | 覆盖项目群与聊天群，发起人必须有目标群权限且能唯一定位。已在空库完成向导后从引导群发起并接收受控摘要，工作区仍为空。 | [R217] · [R218] · [R219] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-165](03-delivery.md#br-165) | 以授权和群身份为依据，不依赖同一目录。 | [R214] · [R213] |
| [BR-166](03-delivery.md#br-166) | 仅显式请求指定的资料，返回前重新核对访问权。 | [R220] · [R214] · [R221] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-167](03-delivery.md#br-167) | 独立请求不携带对方会话，事后获权不能追溯扩大范围。 | [R222] · [R211] · [R223] |
| [BR-168](03-delivery.md#br-168) | 目标管理员可拒绝，拒绝后不披露内部原文，身份失效时不能授权。 | [R224] · [R225] · [R216] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-169](03-delivery.md#br-169) | 每跳独立授权且结构化返回，不能透传下游内部信息。 | [R226] · [R216] · [R227] |
| [BR-170](03-delivery.md#br-170) | 两群均保留卡片，重启仍可见，写入失败回滚。 | [R214] · [R215] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B23 跨群等待与重试](03-delivery.md#b23)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-171](03-delivery.md#br-171) | 验证占位、让位、双向等待与失败队列优先级。 | [R228] · [R229] · [R217] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-172](03-delivery.md#br-172) | 仅接收方管理员可选择优先级，重新排队一次，重启不改变等级。 | [R230] · [R231] · [R232] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-173](03-delivery.md#br-173) | 按决策记录第十九节，忙碌等待 30 秒、排队 5 分钟未启动重试。明确拒绝直接结束，执行中及待审不重发。 | [R233] · [R234] · [R235] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-174](03-delivery.md#br-174) | 自动重试一次后人工决定是否再试或结束，原授权不可借用。 | [R235] · [R236] · [R237] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-175](03-delivery.md#br-175) | 限三跳，排除循环与别名绕过，最深层结束释放上游。 | [R238] · [R227] · [R239] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B24 Goal 自主推进](04-goals.md#b24)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-176](04-goals.md#br-176) | 手动开启自动推进，按冷却时间调度，手动与自动推进共享同一轮预留。 | [R240] · [R241] · [R242] · [R243] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-177](04-goals.md#br-177) | 管理员接收子任务结果并调整计划，代理输出不替代管理员判断。 | [R244] · [R245] · [R246] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-178](04-goals.md#br-178) | 默认独立，也可绑定本群当前版本。已发布版本不得沿用。 | [R247] · [R248] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-179](04-goals.md#br-179) | 由项目群创建者或平台管理员新建，禁止普通成员和非项目群推进。 | [R249] · [R250] · [R251] · [R252] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-180](04-goals.md#br-180) | 新建无固定轮数上限，旧客户端显式限制到达后暂停。 | [R253] · [R254] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-181](04-goals.md#br-181) | 旧限制触发提醒且恢复后重新计数，保留用量。未用付费模型做无限时运行。 | [R255] · [R254] |
| [BR-182](04-goals.md#br-182) | 最终答复的明确结论决定下一状态，缺证据时暂停，禁止引用与示例误触发。 | [R256] · [R257] · [R258] · [R259] |

## [B25 Goal 调度与验收](04-goals.md#b25)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-183](04-goals.md#br-183) | 活动和等待决定共享唯一名额，同群并发启动一个成功，不同群相互独立。 | [R260] · [R261] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-184](04-goals.md#br-184) | 仅当前合格的管理员规划，排除被隐藏和系统锁定成员。 | [R262] · [R263] · [R264] · [R265] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-185](04-goals.md#br-185) | 单次委派一名执行者，结果回到管理员，逐轮审批不能绕过。 | [R245] · [R246] · [R266] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-186](04-goals.md#br-186) | 普通等待和目标委派按优先级比较，用户仍可手动插队。 | [R267] · [R268] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-187](04-goals.md#br-187) | 达成结论需有有效证据，审查要求持续生效。 | [R269] · [R259] · [R270] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-188](04-goals.md#br-188) | 用户本人独立终验，退回后旧决定及普通对话不能代替终验。 | [R271] · [R272] · [R273] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B26 Goal 异常与干预](04-goals.md#b26)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-189](04-goals.md#br-189) | 执行失败通知管理员，避免诊断明文进入公开计划。 | [R245] · [R274] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-190](04-goals.md#br-190) | 必须明确重试或改派，已移除执行者不能继续领取。 | [R245] · [R274] · [R275] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-191](04-goals.md#br-191) | 独立普通对话可发起变更，转述与旧消息不授予权限。 | [R276] · [R277] · [R278] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-192](04-goals.md#br-192) | 管理员提出变更，审核与本人确认后更新，保留历史。 | [R279] · [R244] · [R280] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-193](04-goals.md#br-193) | 暂停、恢复、修改和终止经确认生效，不能通过对话开启自动计费或通过终验。 等待逐轮确认时，采纳暂停或修改建议并重启，普通恢复与对话恢复均不可代替单独批准。 | [R279] · [R281] · [R273] · [R282] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-194](04-goals.md#br-194) | 重启保留轮次与待审批结果，损坏记录不重放。 | [R283] · [R284] · [R285] · [R286] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-195](04-goals.md#br-195) | 冷启动使原运行许可失效，等待用户恢复再规划。 | [R287] · [R285] · [R266] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-196](04-goals.md#br-196) | 无可靠达成证据时暂停，达成也需独立用户决定。 | [R258] · [R259] · [R271] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B27 会话与长期记忆](04-goals.md#b27)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-197](04-goals.md#br-197) | 按决策第二十四节，同群同成员同版本的普通桌面任务复用可信 CLI 会话。引用、交接、Web 隔离执行等不复用。 | [R288] · [R289] · [R290] · [R291] |
| [BR-198](04-goals.md#br-198) | 本群知识与历史经验可持久保存，未经确认的私有内容不能转为共享。 | [R292] · [R293] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-199](04-goals.md#br-199) | 只有本群当前合格管理员可维护，审查者不能代为修改。 | [R294] · [R295] · [R296] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-200](04-goals.md#br-200) | 以最终输出更新，通过审查后重新验证来源，重复提交不重复写入。 | [R297] · [R298] · [R299] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-201](04-goals.md#br-201) | Agent 通过受限检索选择历史和共享知识，限制分页和上下文范围。未验证模型自身的内部缓存。 | [R300] · [R301] · [R302] · [R303] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B28 知识检索](04-goals.md#b28)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-202](04-goals.md#br-202) | 按已确认规则在群内共享，跨群需要授权。 | [R304] · [R305] · [R292] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-203](04-goals.md#br-203) | 项目标签以群编号划分，同目录不互通，切群后旧响应不应进入当前页。 | [R304] · [R301] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-204](04-goals.md#br-204) | 授权成员可直接查询，核对当前成员、权限及版本。 | [R306] · [R301] · [R307] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-205](04-goals.md#br-205) | 非管理员不得直接维护，旧权限不能越过本群管理员。 | [R308] · [R294] · [R295] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-206](04-goals.md#br-206) | 重开数据库、历史检索、分页和 UTF-8 长文本。 | [R292] · [R293] · [R303] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-207](04-goals.md#br-207) | 依据可检索和可恢复的行为验证，不限制底层介质。 | [R292] · [R303] |
| [BR-208](04-goals.md#br-208) | 群成员可进入项目知识、查看共享条目，内部编号和其他群内容不公开。 | [R292] · [R304] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-209](04-goals.md#br-209) | 通过对话向管理员请求维护，确认新增、修改与删除，目标已变更时保留输入。 | [R292] · [R298] · [R295] · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B29 云端首次访问](05-access.md#b29)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-210](05-access.md#br-210) | 直接传环境变量后可登录，多个来源同时设置时报错。 | [R309] · [R310] · [cloud-startup](../../../scripts/ci/cloud-startup.mjs) |
| [BR-211](05-access.md#br-211) | 读取部署目录的配置，字段错误时拒绝启动。 | [R309] · [cloud-startup](../../../scripts/ci/cloud-startup.mjs) |
| [BR-212](05-access.md#br-212) | 无预置凭据时网页用本机初始化码设置密码，重启换码，两名访问者同时提交仅一方成功。 | [R311] · [R310] · [cloud-startup](../../../scripts/ci/cloud-startup.mjs) |
| [BR-213](05-access.md#br-213) | 无邀请或错误码的注册被拒，账号不可登录。 | [R312] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-214](05-access.md#br-214) | 用户自主加入须有效邀请。管理员也可直接建账号并关联席位。 | [R313] · [R314] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-215](05-access.md#br-215) | 仅返回所属群，其他群详情、知识库和同目录另一项目的版本不可见。 | [R315] · [R316] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-216](05-access.md#br-216) | 已成功加入的普通用户直接调建群接口仍被拒。 | [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-217](05-access.md#br-217) | 拒绝修改群成员使用的模型、全局并发及推理强度。 | [R317] · [R318] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) · [member-effort](../../../scripts/ci/member-effort.mjs) |
| [BR-218](05-access.md#br-218) | 拒绝列目录、创建目录和修改工作区，复查没有落盘。 | [R319] · [R320] · [R321] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-219](05-access.md#br-219) | 回环服务核对实际请求、模型与凭据。CLI 配置权限另测，真实厂商 CLI 登录调用未验。 | [R318] · [R322] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) · [member-effort](../../../scripts/ci/member-effort.mjs) |

## [B30 邀请及成员授权](05-access.md#b30)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-220](05-access.md#br-220) | 既有账号通过浏览器链接登录加入，清理地址中的邀请信息。 | [R323] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-221](05-access.md#br-221) | 浏览器输入邀请码，验证账号和会话，再用同一链接失败。 | [R323] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-222](05-access.md#br-222) | 将已有账号关联到另一群，可同时查看两群。 | [R324] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-223](05-access.md#br-223) | 并发注册仅一人成功，失败者不能登录。消费写入失败回滚。 | [R325] · [R314] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-224](05-access.md#br-224) | 新邀请到期值为零，回拨签发日期仍可用，旧过期邀请不复活。 | [R323] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-225](05-access.md#br-225) | 管理员撤销成功，普通成员无权撤销。重启仍无效。 | [R326] · [R327] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-226](05-access.md#br-226) | 读取加入前的历史，发送普通消息与指定成员的提及，拒绝冒用群主身份。 | [invite-startup](../../../scripts/ci/invite-startup.mjs) · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-227](05-access.md#br-227) | 读取执行阶段和实际答复。文件与 Diff 来源为受控服务的交付报告。 | [R328] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-228](05-access.md#br-228) | 本人可停止已在处理的请求，委派任务也有归属检查。 | [R082] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-229](05-access.md#br-229) | 另一位群成员停止失败，原请求继续。 | [R329] · [R071] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-230](05-access.md#br-230) | 服务端拒绝普通成员插队、重排、清空，核对没有副作用。 | [R330] · [R065] |
| [BR-231](05-access.md#br-231) | 结构化规则及旧公告均校验创建者身份。 | [R106] · [R105] |
| [BR-232](05-access.md#br-232) | 核对版本管理权限、取消和项目对象写入，尚未枚举每条版本路由。 | [R119] · [R331] |
| [BR-233](05-access.md#br-233) | 受邀成员可读目标列表，不能创建。 | [R250] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-234](05-access.md#br-234) | 普通成员不能通过新增用户签发邀请。 | [R332] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-235](05-access.md#br-235) | 读取群历史知识，跨群读取和经旧接口直接写入均被拒。 | [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-236](05-access.md#br-236) | 移除后原登录立即失去读写权限，另一群可继续使用。 | [R326] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-237](05-access.md#br-237) | 原连接仍收另一群消息，排除被移出群的事件，历史和任务接口拒绝。 | [R333] · [R328] · [invite-startup](../../../scripts/ci/invite-startup.mjs) · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |

## [B31 账号与设备管理](05-access.md#b31)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-238](05-access.md#br-238) | 码与链接共享消费、到期和撤销状态。 | [R323] · [R314] · [invite-startup](../../../scripts/ci/invite-startup.mjs) |
| [BR-239](05-access.md#br-239) | 每个账号只允许最新登录会话。验证两次独立登录，未按硬件指纹区分物理设备。 | [R334] · [R335] · [session-rotation](../../../scripts/ci/session-rotation.mjs) |
| [BR-240](05-access.md#br-240) | 旧 HTTP、空闲长连接和延迟事件失效，登录失败不挤掉当前会话。 | [R336] · [R337] · [R338] · [session-rotation](../../../scripts/ci/session-rotation.mjs) |
| [BR-241](05-access.md#br-241) | 账号清单含离群用户，心跳改变在线状态，非管理员禁止读取。 | [R339] · [web-accounts](../../../scripts/ci/web-accounts.mjs) |
| [BR-242](05-access.md#br-242) | 管理员可重置他人密码，短密码和越权请求被拒。 | [R340] · [web-accounts](../../../scripts/ci/web-accounts.mjs) |
| [BR-243](05-access.md#br-243) | 停用后撤销凭据，启用后重新登录，保留已移除的群限制。 | [R341] · [R342] · [R343] · [disabled-account](../../../scripts/ci/disabled-account.mjs) |
| [BR-244](05-access.md#br-244) | 在线和离线账号的旧凭据均撤销，其他会话不受影响。 | [R344] · [R345] · [web-accounts](../../../scripts/ci/web-accounts.mjs) |
| [BR-245](05-access.md#br-245) | 管理员先取消再确认删除，用户退出登录，保护最后一位管理员。 | [R346] · [R347] · [deleted-accounts](../../../scripts/ci/deleted-accounts.mjs) |
| [BR-246](05-access.md#br-246) | 移除后保留已开始的请求和完成结果，重启再读。 | [R348] · [R349] · [removal-queue](../../../scripts/ci/removal-queue.mjs) |
| [BR-247](05-access.md#br-247) | 移出时取消该群该用户的等待项，不取消同群其他用户的任务。 | [R350] · [R351] · [removal-queue](../../../scripts/ci/removal-queue.mjs) |

## [B32 账号生命周期](05-access.md#b32)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-248](05-access.md#br-248) | 重启后旧消息内容和原作者标识保留。抽查任务与消息，未穷举全部历史表。 | [R346] · [R352] · [deleted-accounts](../../../scripts/ci/deleted-accounts.mjs) |
| [BR-249](05-access.md#br-249) | 两种删除入口均保留原显示名并标注已删除。 | [R346] · [deleted-accounts](../../../scripts/ci/deleted-accounts.mjs) |
| [BR-250](05-access.md#br-250) | 同账号两群均保留运行中任务，取消等待任务，重新启用后不重放。 | [R353] · [R354] · [disabled-account](../../../scripts/ci/disabled-account.mjs) |
| [BR-251](05-access.md#br-251) | 管理员重置密码后旧登录仍可访问。 | [R355] · [web-accounts](../../../scripts/ci/web-accounts.mjs) |
| [BR-252](05-access.md#br-252) | 对本人修改密码验证当前会话及下一次登录。 | [R355] · [web-accounts](../../../scripts/ci/web-accounts.mjs) |
| [BR-253](05-access.md#br-253) | 另一用户可见昵称和头像，账号名不变，重启能读取，跨群按权限过滤。 | [R356] · [R357] · [account-profile](../../../scripts/ci/account-profile.mjs) |
| [BR-254](05-access.md#br-254) | 两套工作台主动退出，其他群身份和既有记录保留。 | [R358] · [leave-group](../../../scripts/ci/leave-group.mjs) |
| [BR-255](05-access.md#br-255) | 注销本人确认密码，旧会话退出，保留历史署名。 | [R352] · [R347] · [deleted-accounts](../../../scripts/ci/deleted-accounts.mjs) |
| [BR-256](05-access.md#br-256) | 个人任务与 Token 分账号显示，区分缺失和已知值，核对分页统计。 | [R359] · [R360] · [personal-history](../../../scripts/ci/personal-history.mjs) |

## [B33 群生命周期](05-access.md#b33)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-257](05-access.md#br-257) | 改名和头像重启保留，同名群独立，忽略写入回滚。 | [R361] · [R362] · [group-profile](../../../scripts/ci/group-profile.mjs) |
| [BR-258](05-access.md#br-258) | 切换持久化，成员相对路径同步，拒绝越界和正在执行时切换。 | [R363] · [R364] · [R365] · [workspace-switch](../../../scripts/ci/workspace-switch.mjs) |
| [BR-259](05-access.md#br-259) | 仅合法管理员能改派。旧远程记录与本地 CLI 名称并存时拒绝，原身份保留。 | [R366] · [R367] · [R368] · [manager-transfer](../../../scripts/ci/manager-transfer.mjs) |
| [BR-260](05-access.md#br-260) | 创建者及平台管理员可归档和恢复，重启后可发言。 | [R369] · [R370] · [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-261](05-access.md#br-261) | 验证正式项目、归档项目、取消和确认，拒绝过期凭据及无权用户。 | [R371] · [R372] · [project-deletion](../../../scripts/ci/project-deletion.mjs) |
| [BR-262](05-access.md#br-262) | 历史消息、版本和反馈只读，任务保留终止记录。 | [R373] · [R374] · [R375] · [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-263](05-access.md#br-263) | 普通发送、指定成员、重试和后续 Wave 均受限。 | [R376] · [R377] · [R378] · [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-264](05-access.md#br-264) | 取消不停止运行，队列、活动目标和会话变化须重做确认。 | [R379] · [R380] · [R372] · [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-265](05-access.md#br-265) | 事务完成才发中断。关闭排队和活动目标，重启不重放。 | [R381] · [R382] · [R383] · [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-266](05-access.md#br-266) | 只清理归属当前群的消息、任务、成员、版本、路线图和规则，忽略写入回滚。 | [R384] · [R385] · [R386] · [project-deletion](../../../scripts/ci/project-deletion.mjs) |
| [BR-267](05-access.md#br-267) | 长期知识加密隔离，目录、Git、账号及共享目录中的另一群保留。 | [R387] · [R388] · [project-deletion](../../../scripts/ci/project-deletion.mjs) |

## [B34 目录与管理员切换](05-access.md#b34)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-268](05-access.md#br-268) | 旧消息、版本和历史运行保留，后续不使用旧执行上下文。 | [R389] · [workspace-switch](../../../scripts/ci/workspace-switch.mjs) |
| [BR-269](05-access.md#br-269) | 保留成员、群公告和群知识。网页不迁移主机私有记忆。 | [R363] · [R390] · [workspace-switch](../../../scripts/ci/workspace-switch.mjs) |
| [BR-270](05-access.md#br-270) | 多个成员、版本及旧存储槽都失效，切回也不复活，失败回滚。 | [R389] · [R391] · [R289] · [workspace-switch](../../../scripts/ci/workspace-switch.mjs) |
| [BR-271](05-access.md#br-271) | 两端目录文件清单及样本字节保持不变。 | [R389] · [R392] · [workspace-switch](../../../scripts/ci/workspace-switch.mjs) |
| [BR-272](05-access.md#br-272) | 每次真正改派只写一张交接卡，不自动派发，首次直接任务按任期接收。 | [R393] · [R394] · [R395] · [manager-transfer](../../../scripts/ci/manager-transfer.mjs) |
| [BR-273](05-access.md#br-273) | 进度、待办、版本、目标、已确认决定和记忆职责采用摘要，私有内容不外泄。 | [R396] · [R397] · [R398] · [R399] · [manager-transfer](../../../scripts/ci/manager-transfer.mjs) |
| [BR-274](05-access.md#br-274) | 直接移除与永久移除入口保护项目管理员。 | [R400] · [R401] |
| [BR-275](05-access.md#br-275) | 群设置不提供克隆操作。另行核查群命令、网页及桌面 API。 | [核查 api.ts](../../../src/api.ts) · [核查 lib.rs](../../../src-tauri/src/lib.rs) · [核查 web.rs](../../../src-tauri/src/web.rs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B35 Agent 生命周期](06-agents.md#b35)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-276](06-agents.md#br-276) | 同一 CLI 可保留两个成员，各自持有设置。 | [R402] · [R403] · [member-effort](../../../scripts/ci/member-effort.mjs) |
| [BR-277](06-agents.md#br-277) | 同一 CLI 的提示和会话按成员、群和版本隔离。 | [R403] · [R042] · [R288] · [worker-profiles](../../../scripts/ci/worker-profiles.mjs) |
| [BR-278](06-agents.md#br-278) | 同 CLI 成员编辑不修改共享登录配置。没有使用外部账号实测登录。 | [R402] · [R404] |
| [BR-279](06-agents.md#br-279) | 名称、头像、角色和私有提示独立，普通成员不能读取提示。 | [R402] · [R405] · [worker-profiles](../../../scripts/ci/worker-profiles.mjs) |
| [BR-280](06-agents.md#br-280) | 同群成员分别切换 CLI、配置模型和推理档位，重启后复查。 | [R406] · [R407] · [member-effort](../../../scripts/ci/member-effort.mjs) · [member-model](../../../scripts/ci/member-model.mjs) |
| [BR-281](06-agents.md#br-281) | 成员目录可以独立，工具权限按成员生效。 | [R363] · [R408] · [member-tools](../../../scripts/ci/member-tools.mjs) · [workspace-switch](../../../scripts/ci/workspace-switch.mjs) |
| [BR-282](06-agents.md#br-282) | 同一成员改模型或角色后重开保留原会话。 | [R288] · [R409] · [cli-switch](../../../scripts/ci/cli-switch.mjs) |
| [BR-283](06-agents.md#br-283) | 换工具清除旧密钥、配置及会话，切回不能恢复旧状态。 | [R410] · [R411] · [cli-switch](../../../scripts/ci/cli-switch.mjs) |
| [BR-284](06-agents.md#br-284) | 移除不销毁历史，保留最终回复与运行结果。 | [R412] · [R413] · [removal-queue](../../../scripts/ci/removal-queue.mjs) |
| [BR-285](06-agents.md#br-285) | 移除时取消本成员的等待项，不影响其他执行者。 | [R412] · [R414] · [removal-queue](../../../scripts/ci/removal-queue.mjs) |
| [BR-286](06-agents.md#br-286) | 运行全部完成后生效，期间不能接新工作，失败和重启也收尾。 | [R415] · [R412] · [R413] · [removal-queue](../../../scripts/ci/removal-queue.mjs) |

## [B36 接入与模型](06-agents.md#b36)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-287](06-agents.md#br-287) | 本地内置 CLI 可建成员，不运行真实付费 CLI。 | [R416] · [R025] · [adapter-scope](../../../scripts/ci/adapter-scope.mjs) |
| [BR-288](06-agents.md#br-288) | 通过成员密钥访问回环服务，调用配置正确且群状态不披露密钥。 | [R407] · [R417] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-289](06-agents.md#br-289) | 拒绝创建远程执行器，也不能把遗留记录当作本地成员改派。 | [R418] · [R417] · [R368] · [adapter-scope](../../../scripts/ci/adapter-scope.mjs) · [manager-transfer](../../../scripts/ci/manager-transfer.mjs) |
| [BR-290](06-agents.md#br-290) | 自定义适配器不出现在候选中，接口拒绝任意命令和自定义工具。 | [R417] · [R416] · [adapter-scope](../../../scripts/ci/adapter-scope.mjs) |
| [BR-291](06-agents.md#br-291) | 主动取回模型，核对授权、响应、请求次数及配置变化。 | [R419] · [R322] · [member-catalog](../../../scripts/ci/member-catalog.mjs) |
| [BR-292](06-agents.md#br-292) | 失败返回内置候选，不覆盖未保存模型。 | [R420] · [R421] · [member-catalog](../../../scripts/ci/member-catalog.mjs) |
| [BR-293](06-agents.md#br-293) | 手输入库，重新打开仍可见，错误格式被拒。 | [R407] · [R422] · [member-model](../../../scripts/ci/member-model.mjs) |
| [BR-294](06-agents.md#br-294) | 发送及领取前检测，部分不可用时整条拒发，修复后可重新派发。 | [R423] · [R424] · [member-availability](../../../scripts/ci/member-availability.mjs) |
| [BR-295](06-agents.md#br-295) | 明确指定的模型不自动替换，查询失败不会改保存值。未验证厂商内部路由。 | [R425] · [R426] · [R427] · [member-catalog](../../../scripts/ci/member-catalog.mjs) |

## [B37 ChatBot 边界](06-agents.md#b37)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-296](06-agents.md#br-296) | ChatBot 不能当项目管理员。普通聊天默认响应与管理权限分离。 | [R366] · [R263] · [R428] · [R429] |
| [BR-297](06-agents.md#br-297) | 成员提及触发回环请求，展示回复，会话窗口分人隔离。 | [R430] · [R041] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-298](06-agents.md#br-298) | 允许参与委派和受控项目查询，不授权代表群披露。 | [R089] · [R306] · [goal-lifecycle](../../../scripts/ci/goal-lifecycle.mjs) |
| [BR-299](06-agents.md#br-299) | 通过完成事务核对 ChatBot 审查和独立审查人权限。 | [R089] · [R431] |
| [BR-300](06-agents.md#br-300) | 自定义 URL、密钥、模型和 HTTP 请求按成员绑定。 | [R432] · [R407] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-301](06-agents.md#br-301) | 自建兼容服务用回环 HTTP 验证，未接公网模型。 | [R433] · [R434] · [invited-configuration](../../../scripts/ci/invited-configuration.mjs) |
| [BR-302](06-agents.md#br-302) | 仅机器人时可进入引导群，后续增加 CLI 保留历史。 | [R007] |
| [BR-303](06-agents.md#br-303) | 仅机器人时禁止建项目群，普通聊天可用。 | [R016] |
| [BR-304](06-agents.md#br-304) | 保留受控上下文，跳过工作区预读。核对实际 HTTP 指令没有附加本地目录。 | [R108] · [R435] · [R306] · [goal-lifecycle](../../../scripts/ci/goal-lifecycle.mjs) |
| [BR-305](06-agents.md#br-305) | ChatBot 使用对话通道，不授予 CLI 工作区写入权限。未验证外部服务自身行为。 | [R435] · [R436] |
| [BR-306](06-agents.md#br-306) | 不启动 Wiki 和 CLI 工具，未给机器人授权主机命令。 | [R435] · [R437] |
| [BR-307](06-agents.md#br-307) | 不授予项目 Git 操作，即使输出带指令也不能代行。 | [R437] · [R436] |
| [BR-308](06-agents.md#br-308) | 真实 ChatBot 成员提交建议，管理员复核前不得提交终验，最终仅采纳管理员证据。 | [R263] · [R428] · [goal-lifecycle](../../../scripts/ci/goal-lifecycle.mjs) |

## [B38 宣传功能范围](06-agents.md#b38)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-309](06-agents.md#br-309) | 入口及命令退役，遗留任务不重放，历史保留。 | [R438] · [R439] · [R440] · [retired-marketing](../../../scripts/ci/retired-marketing.mjs) |

## [B39 Playground 展示](06-agents.md#b39)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-310](06-agents.md#br-310) | 经典与预览工作台可进入场景，持久保存。 | [R441] · [scene-room](../../../scripts/ci/scene-room.mjs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-311](06-agents.md#br-311) | 点击成员打开任务面板并向指定成员派发。 | [R442] · [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) |
| [BR-312](06-agents.md#br-312) | 静态映射及执行优先级，桌面观察工作和暂停两态。 | [V001] · [V002] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-313](06-agents.md#br-313) | 仅显示真实委派边，包含目标委派。 | [R442] · [V003] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [goal-lifecycle](../../../scripts/ci/goal-lifecycle.mjs) |
| [BR-314](06-agents.md#br-314) | 四张交接卡及错误来源过滤。 | [R393] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [V004] |
| [BR-315](06-agents.md#br-315) | 展示跨群授权状态，屏蔽未获授权的答复。 | [R214] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-316](06-agents.md#br-316) | 任务摘要和流式进度同时可见。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-317](06-agents.md#br-317) | 配色和头饰按角色编号保存。 | [R441] · [scene-room](../../../scripts/ci/scene-room.mjs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-318](06-agents.md#br-318) | 更换布局、调整顺序、取消恢复默认，留存已保存配置。 | [R441] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-319](06-agents.md#br-319) | 主题共享，刷新和重启后恢复。 | [R441] · [scene-room](../../../scripts/ci/scene-room.mjs) |

## [B40 Playground 操作](06-agents.md#b40)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-320](06-agents.md#br-320) | 通过场景进入成员详情。资料保存另由成员测试覆盖。 | [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) · [worker-profiles](../../../scripts/ci/worker-profiles.mjs) |
| [BR-321](06-agents.md#br-321) | 当前与历史用量分开，翻页核对运行编号及权限。 | [R443] · [R444] · [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-322](06-agents.md#br-322) | 桌面场景检查执行阶段与当前进度。实时增量另由群聊验证。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-323](06-agents.md#br-323) | 通过网页场景公开发送消息，验证目标和任务数量。 | [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) |
| [BR-324](06-agents.md#br-324) | 桌面场景内确认暂停、恢复到新运行并停止，核对 IPC 目标及顺序。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-325](06-agents.md#br-325) | 区分 Token 已知和未知值，核对总任务量。 | [R443] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) |
| [BR-326](06-agents.md#br-326) | 拖放只选择接收者，确认后只派发一次。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-327](06-agents.md#br-327) | 创建者之外的成员与管理员都不能改共享场景。 | [R445] · [R441] · [scene-room](../../../scripts/ci/scene-room.mjs) |
| [BR-328](06-agents.md#br-328) | 切换项目清空旧草稿和历史，另一群不新增任务。 | [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) |

## [B41 监控和日志](06-agents.md#b41)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-329](06-agents.md#br-329) | 仅平台管理员可查看跨群汇总。 | [R446] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-330](06-agents.md#br-330) | 多群任务合计，按历史 Agent 归属。 | [R447] · [R448] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-331](06-agents.md#br-331) | 按终态统计成功失败，核对平均耗时及缺失样本。 | [R446] · [V005] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-332](06-agents.md#br-332) | 已知费用与估算分开，未知不当作零。 | [R449] · [R450] · [worker-profiles](../../../scripts/ci/worker-profiles.mjs) · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-333](06-agents.md#br-333) | 核对用户、模型和分组分页，拒绝读取私有提示。 | [R447] · [R448] · [worker-profiles](../../../scripts/ci/worker-profiles.mjs) |
| [BR-334](06-agents.md#br-334) | 运行、目标和版本分开核对，不将重试覆盖为最后一次。 | [R451] · [goal-lifecycle](../../../scripts/ci/goal-lifecycle.mjs) · [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) |
| [BR-335](06-agents.md#br-335) | 日周月边界及自定义日期范围，测试环境为本地时区。 | [V006] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-336](06-agents.md#br-336) | 系统采样校验，浏览器检查内存与磁盘，未用独立系统工具校准数值。 | [R452] · [R453] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-337](06-agents.md#br-337) | 查看 CLI 状态与在线人数，不发真实推理请求。 | [R454] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-338](06-agents.md#br-338) | 阈值等于上限也告警，恢复前不重复告警。 | [R455] · [R456] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) · [V007] |
| [BR-339](06-agents.md#br-339) | 缺失测量不能表示恢复，告警不停止任务。 | [R456] · [V008] |
| [BR-340](06-agents.md#br-340) | 筛选更新、分页游标及旧请求去重。 | [R457] · [V009] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-341](06-agents.md#br-341) | 导出 501 条不重复记录，检查清理和失败回滚。 | [R458] · [R459] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-342](06-agents.md#br-342) | 查询任务链，归属未确认时只展示当前运行。 | [R451] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-343](06-agents.md#br-343) | 检查旧日志、检索与导出中的敏感标记，未穷举所有文本格式。 | [R460] · [R461] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |

## [B42 通知](06-agents.md#b42)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-344](06-agents.md#br-344) | 按账号隔离已读与未读，重新核对提及身份。 | [R462] · [R463] · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) |
| [BR-345](06-agents.md#br-345) | 桌面调用与浏览器禁用路径可复现。未实测两个系统的通知展示。 | [R464] · [V010] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-346](06-agents.md#br-346) | 用户激活后才播放，禁用音频不影响可视通知，未验证真实扬声器。 | [V011] · [V012] |
| [BR-347](06-agents.md#br-347) | 任务结果、静默、提及、审批、提问、目标、版本、登录与资源按类型核对，未逐个触发所有禁用类别。 | [R462] · [R272] · [R173] · [R465] · [R466] · [R463] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [platform-monitor](../../../scripts/ci/platform-monitor.mjs) · [goal-lifecycle](../../../scripts/ci/goal-lifecycle.mjs) |
| [BR-348](06-agents.md#br-348) | 仅核对固定信号分发与入口，未发现个性化订阅设置。 | [V013] |
| [BR-349](06-agents.md#br-349) | 详情核对公开答复、提问和目标身份。 | [R467] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-350](06-agents.md#br-350) | 直接批准或拒绝，验证取消、报告核对和重复决定。 | [R468] · [R173] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-351](06-agents.md#br-351) | 网页和桌面的通知面板均无重试按钮。 | [platform-monitor](../../../scripts/ci/platform-monitor.mjs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |

## [B43 桌面更新](07-desktop.md#b43)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-352](07-desktop.md#br-352) | 工作台就绪后自动检查，网页不触发，核对发布平台。 | [R469] · [R470] · [桌面](../../../scripts/ci/desktop-startup.mjs) · [V014] |
| [BR-353](07-desktop.md#br-353) | 确认更新前不下载，下载期间按钮禁用。只向安装步骤提交已返回的路径，失败后展示提示。真实安装另验。 | [R471] · [R472] · [W001] · [R473] · [W002] · [V015] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-354](07-desktop.md#br-354) | 忽略当前版本或稍后，均没有下载和安装请求。 | [R469] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-355](07-desktop.md#br-355) | 临时桌面管理员更新或回滚后自动恢复，密码仍可验证，拒绝重复建号。 | [R474] · [R475] |
| [BR-356](07-desktop.md#br-356) | 重开后解密合成成员密钥、读取原模型及会话编号，未连接厂商。 | [R474] · [R475] |
| [BR-357](07-desktop.md#br-357) | 核对群、成员、历史消息、任务和事件，恢复损坏消息后核对事件序号。 | [R475] · [R476] |
| [BR-358](07-desktop.md#br-358) | 在备份中核对 Goal、版本、路线图、Wave 记录。未跑跨发布版本迁移。 | [R475] |
| [BR-359](07-desktop.md#br-359) | 本机记忆、设置样本及密钥同步保留，未验证系统 WebView 存储迁移。 | [R475] · [R477] |
| [BR-360](07-desktop.md#br-360) | 运行集合变化或用户拒绝都不停止，等待项保留，工作进程未结束不安装。 | [R478] · [R479] · [R480] · [核查 update.rs](../../../src-tauri/src/commands/update.rs) |
| [BR-361](07-desktop.md#br-361) | 校验 SQLite WAL、配置和程序副本，拒绝不完整的备份。 | [R475] · [R481] |
| [BR-362](07-desktop.md#br-362) | 损坏密钥、缺少程序和数据库恢复单独核对。真实安装器失败另验。 | [R477] · [R476] · [R482] |

## [B44 备份与迁移边界](07-desktop.md#b44)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-363](07-desktop.md#br-363) | 检查更新与设置中的手动整机备份入口，另查公开命令。 | [核查 update.rs](../../../src-tauri/src/commands/update.rs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-364](07-desktop.md#br-364) | 更新和设置不提供定时备份操作，另查备份触发条件。 | [核查 update.rs](../../../src-tauri/src/commands/update.rs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-365](07-desktop.md#br-365) | 更新和设置不提供整机恢复，另查回滚由更新流程控制。 | [R483] · [核查 update.rs](../../../src-tauri/src/commands/update.rs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-366](07-desktop.md#br-366) | 检查跨设备迁移入口，另行核查更新助手的程序和平台限制。 | [核查 update.rs](../../../src-tauri/src/commands/update.rs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-367](07-desktop.md#br-367) | 更新需有效副本和可恢复数据，假成功回滚。 | [R481] · [R484] · [R474] |

## [B45 扩展与语音边界](07-desktop.md#b45)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-368](07-desktop.md#br-368) | 两套工作台隐藏入口，打开群不发现扩展。 | [桌面](../../../scripts/ci/desktop-startup.mjs) · [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-369](07-desktop.md#br-369) | 拒绝发现和启用请求，界面隐藏。 | [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-370](07-desktop.md#br-370) | 禁用语音入口和对外代理。 | [group-archive](../../../scripts/ci/group-archive.mjs) · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-371](07-desktop.md#br-371) | 禁用语音会议调用，拒绝转发事件。 | [group-archive](../../../scripts/ci/group-archive.mjs) |
| [BR-372](07-desktop.md#br-372) | 内部服务仍可注册，打开群不请求扩展。 | [R485] · [group-archive](../../../scripts/ci/group-archive.mjs) |

## [B46 外观与交互](07-desktop.md#b46)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-373](07-desktop.md#br-373) | 旧主题映射到明暗两档，第三种跟随系统，跨重启保持选择。 | [V016] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-374](07-desktop.md#br-374) | 调整字号后检查输入区有效字号。 | [桌面](../../../scripts/ci/desktop-startup.mjs) · [compact-web](../../../scripts/ci/compact-web.mjs) |
| [BR-375](07-desktop.md#br-375) | 紧凑密度重启后检查真实间距。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-376](07-desktop.md#br-376) | 拖动与方向键调整侧栏并测量实际宽度。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-377](07-desktop.md#br-377) | 折叠、重启展开、窄屏关闭抽屉。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-378](07-desktop.md#br-378) | 验证组合键、换行和恢复默认后发送。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-379](07-desktop.md#br-379) | 核对代码高亮、原文保留和转义。 | [V017] · [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-380](07-desktop.md#br-380) | 默认收起，首次展开才读取。 | [桌面](../../../scripts/ci/desktop-startup.mjs) |
| [BR-381](07-desktop.md#br-381) | 浏览器模拟手机和平板验证两套工作台、导航、设置、消息和触控尺寸。未覆盖全部页面与真机。 | [compact-web](../../../scripts/ci/compact-web.mjs) |
| [BR-382](07-desktop.md#br-382) | 桌面与网页共用群内业务并按授权展示。尚未逐页验证对等性，系统托盘和更新仅桌面。 | [scene-dispatch](../../../scripts/ci/scene-dispatch.mjs) · [桌面](../../../scripts/ci/desktop-startup.mjs) · [compact-web](../../../scripts/ci/compact-web.mjs) |
| [BR-383](07-desktop.md#br-383) | 首次询问，有托盘才允许隐藏，未操作系统弹窗。 | [R486] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) |
| [BR-384](07-desktop.md#br-384) | 偏好本机保存、允许清空，损坏时回到询问。 | [R487] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) |

## [B47 后台与退出](07-desktop.md#b47)

| 规则 | 核对内容与边界 | 测试或核查入口 |
| --- | --- | --- |
| [BR-385](07-desktop.md#br-385) | Windows 临时数据目录下关闭至托盘，仍有运行中与等待任务，同一窗口隐藏期间完成六项串行回复的校验。模拟成员。 | [R486] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) · [Windows 专项](../../../scripts/ci/native-windows.py) |
| [BR-386](07-desktop.md#br-386) | Windows 临时目录实测隐藏时自动派发目标，缺判决暂停，确认继续后重启再次暂停。路线图批准、Wave 执行和预验收后停在人工验收前。 | [R486] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) · [Windows 专项](../../../scripts/ci/native-windows.py) |
| [BR-387](07-desktop.md#br-387) | Windows 临时目录下实际派发两条工作，通知关联运行详情、跳转、已读均通过。跨群请求、应答及返回恰好一次，系统气泡与声音待验。 | [R486] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) · [核查 lib.rs](../../../src-tauri/src/lib.rs) · [窗口交互](../../../scripts/ci/native-windows-ipc.mjs) · [Windows 专项](../../../scripts/ci/native-windows.py) |
| [BR-388](07-desktop.md#br-388) | 显式退出与关闭偏好分离，逐次确认运行集合。 | [R486] · [R480] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) |
| [BR-389](07-desktop.md#br-389) | 确认后等待运行结束，重启仅保留排队工作。真实系统退出路径另验。 | [R478] · [R085] · [核查 tray.rs](../../../src-tauri/src/operations/desktop/tray.rs) |
| [BR-390](07-desktop.md#br-390) | Windows 和 Linux 配置生成验证，默认不自动开启，不覆盖已有设置。未修改实际登录自启。 | [R488] · [R489] |
| [BR-391](07-desktop.md#br-391) | 验证同目录互斥与隔离配置并存，Windows 原生验证第二次启动正常退出。Linux 另验。 | [R490] · [原生启动](../../../scripts/ci/native-entry.mjs) |
| [BR-392](07-desktop.md#br-392) | Windows 临时目录两次恢复同一窗口并关闭，禁用唤醒动作会失败。系统未必授予前台焦点。默认目录打开锁时报错误 5。 | [R490] · [核查 instance.rs](../../../src-tauri/src/operations/desktop/instance.rs) · [原生启动](../../../scripts/ci/native-entry.mjs) · [Windows 专项](../../../scripts/ci/native-windows.py) |

[R001]: ../../../src-tauri/src/accounts/desktop.rs "accounts::desktop::tests::fresh_desktop_requires_an_admin_even_after_reopening"
[R002]: ../../../src-tauri/src/accounts/desktop.rs "accounts::desktop::tests::failed_owner_link_rolls_back_account_and_step"
[R003]: ../../../src-tauri/src/accounts/desktop.rs "accounts::desktop::tests::legacy_and_web_databases_cannot_be_claimed"
[R004]: ../../../src-tauri/src/accounts/desktop.rs "accounts::desktop::tests::local_identity_and_wizard_progress_survive_restart"
[R005]: ../../../src-tauri/src/groups/team.rs "groups::team::tests::new_desktop_uses_confirmed_installed_intersection_and_preserves_codex_settings"
[R006]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::confirmed_installed_clis_survive_restart_without_seed_or_welcome_duplication"
[R007]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::resume_empty_then_chatbot_then_codex_preserves_history_and_keys"
[R008]: ../../../src-tauri/src/agents/desktop_setup.rs "agents::desktop_setup::tests::explicit_codex_destination_is_reviewed_and_bound_to_execution"
[R009]: ../../../src-tauri/src/agents/desktop_setup.rs "agents::desktop_setup::tests::preview_is_bound_to_one_confirmation_and_only_local_profiles"
[R010]: ../../../src-tauri/src/agents/desktop_setup.rs "agents::desktop_setup::tests::invalid_or_replaced_previews_and_failed_writes_leave_no_partial_config"
[R011]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::unreadable_keys_allow_skip_without_erasing_saved_credentials"
[R012]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::no_agent_means_empty_workbench_even_after_restart"
[R013]: ../../../src-tauri/src/groups/guide_access.rs "groups::guide_access::tests::direct_requests_cannot_bypass_first_run"
[R014]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::every_confirmed_tool_resolves_to_an_executable_adapter"
[R015]: ../../../src-tauri/src/groups/guide_access.rs "groups::guide_access::tests::guide_visibility_and_group_creation_have_separate_requirements"
[R016]: ../../../src-tauri/src/groups/project.rs "groups::project::tests::desktop_requires_cli_access_but_chatbot_users_can_create_a_chat"
[R017]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::failed_welcome_rolls_back_guide_and_setup_progress"
[R018]: ../../../src-tauri/src/groups/guide.rs "groups::guide::tests::completed_guide_rejects_archive_deletion_and_member_changes_across_restart"
[R019]: ../../../src-tauri/src/groups/guide_access.rs "groups::guide_access::tests::guide_protection_applies_only_to_marked_desktop_databases"
[R020]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::guide_cli_ignores_member_overrides_and_cleans_up_after_each_run"
[R021]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::guide_context_keeps_chat_without_repository_context"
[R022]: ../../../src-tauri/src/groups/project.rs "groups::project::tests::invalid_directory_or_team_never_creates_a_partial_project"
[R023]: ../../../src-tauri/src/groups/project.rs "groups::project::tests::projects_share_a_directory_but_keep_separate_teams_and_order_after_reopen"
[R024]: ../../../src-tauri/src/groups/project.rs "groups::project::tests::guided_desktop_restart_keeps_only_selected_agents_in_the_roster"
[R025]: ../../../src-tauri/src/groups/team.rs "groups::team::tests::catalog_includes_all_five_cli_tools_and_no_system_role"
[R026]: ../../../src-tauri/src/groups/dispatch.rs "groups::dispatch::tests::explicit_targets_preserve_first_mention_order_and_never_fall_back"
[R027]: ../../../src-tauri/src/groups/dispatch.rs "groups::dispatch::tests::stale_mentions_reject_the_entire_message_even_with_a_valid_first_target"
[R028]: ../../../src-tauri/src/groups/dispatch.rs "groups::dispatch::tests::simultaneous_senders_commit_whole_batches_in_message_order"
[R029]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::group_fifo_preserves_insert_order_for_equal_timestamps_and_reverse_ids"
[R030]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::group_fifo_blocks_both_busy_and_idle_agents"
[R031]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::group_fifo_parallel_claims_commit_a_single_start_and_output"
[R032]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::collaboration_retries_preserve_assignment_and_admin_receives_one_summary"
[R033]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::collaboration_failed_delegation_rolls_back_parent_and_response"
[R034]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::group_fifo_drain_and_failed_claim_leave_the_head_queued"
[R035]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::group_fifo_blocks_overtaking_but_not_a_group_sharing_the_directory"
[R036]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_failure_no_dispatch_after_new_message_or_restart"
[R037]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_jump_success_cannot_unpause_or_retry_the_failure"
[R038]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::isolated_tasks_only_see_user_history_through_their_root"
[R039]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::quote_and_delegation_link_only_the_selected_final_reply"
[R040]: ../../../src-tauri/src/groups/delivery.rs "groups::delivery::tests::quoted_and_delegated_results_share_only_the_visible_reply"
[R041]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::chatbot_summary_excludes_legacy_and_other_recipients"
[R042]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::cli_sessions_are_scoped_to_independent_work_after_upgrade"
[R043]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::ordered_handoff_is_bound_once_after_restart_without_dispatching_anyone"
[R044]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::cross_group_names_and_unrelated_intervening_tasks_cannot_consume_an_offer"
[R045]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::pending_offers_never_cross_releases_and_legacy_dispatches_still_match"
[R046]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::retry_handoff_reaches_the_waiting_recipient_not_a_later_request"
[R047]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::collaboration_handoff_reaches_only_the_next_run_and_survives_reopen"
[R048]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::handoff_warnings_allow_the_waiting_agent_to_finish_without_upstream_output"
[R049]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::retry_uses_only_its_original_handoff_and_does_not_consume_the_next_one"
[R050]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::only_a_complete_quote_can_defer_an_addressed_handoff"
[R051]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::quote_lookup_rejects_hidden_future_and_incomplete_messages"
[R052]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::quoted_replies_do_not_consume_pending_handoffs"
[R053]: ../../../src-tauri/src/groups/delegation.rs "groups::delegation::tests::nested_delegation_obeys_depth_and_summary_waits_for_leaf"
[R054]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_replacing_failed_delegate_does_not_block_summary"
[R055]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::control_lines_in_fenced_or_indented_code_are_plain_examples"
[R056]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::refusal_invalid_and_missing_are_warnings_without_private_fields"
[R057]: ../../../src-tauri/src/groups/handoff.rs "groups::handoff::tests::retry_sources_require_one_consistent_lineage_even_when_the_receipt_exists"
[R058]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_jump_failure_blocks_until_both_decisions_and_termination_is_local"
[R059]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::retry_is_new_and_keeps_edits_and_supplements_without_changing_siblings"
[R060]: ../../../src-tauri/src/web.rs "web::acl_tests::queue_web_retry_returns_the_persisted_replacement_and_denies_stale_members"
[R061]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::failed_decision_write_rolls_back_new_attempt_and_keeps_quote"
[R062]: ../../../src-tauri/src/groups/queue/tests/retirement.rs "groups::queue::tests::retirement::failed_can_retry_only_with_an_available_replacement"
[R063]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::automatic_followups_cannot_release_a_pause_without_explicit_jump"
[R064]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::terminating_from_a_delegate_cancels_only_siblings_of_the_original_request"
[R065]: ../../../src-tauri/src/web.rs "web::acl_tests::queue_creator_and_platform_admin_control_other_members_work"
[R066]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_restart_preserves_interrupted_output_instead_of_reexecuting"
[R067]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::multiple_failures_pause_across_restart_and_jumps_only_release_one_item"
[R068]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::review_priority_is_stable_across_reorder_restart_and_background_fifo"
[R069]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::pending_jump_precedes_retry_and_order_survives_restart"
[R070]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::reorder_rejects_stale_or_duplicate_ids_and_never_clears_background_runs"
[R071]: ../../../src-tauri/src/web.rs "web::acl_tests::queue_legacy_cancel_cannot_touch_another_requester"
[R072]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_edit_is_scoped_to_one_run_and_replaces_stale_instructions"
[R073]: ../../../src-tauri/src/scheduler/wave_tests.rs "scheduler::wave_tests::editing_an_assignment_cannot_inject_quoted_conversation_or_keep_an_old_instruction"
[R074]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::pending_queue_cancelling_a_running_task_needs_a_decision"
[R075]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::cancelled_worker_must_exit_before_a_new_wakeup_can_start_the_next_run"
[R076]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::controls_late_output_cannot_change_an_interrupted_task"
[R077]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::controls_resume_keeps_original_and_partial_output_in_a_new_attempt"
[R078]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::controls_continuation_respects_jumps_and_replacement_never_inherits_agent_output"
[R079]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::controls_append_runs_before_siblings_and_does_not_publish_partial_work"
[R080]: ../../../src-tauri/src/groups/continuation.rs "groups::continuation::tests::conflict_checks_include_early_append_even_when_the_prompt_budget_is_full"
[R081]: ../../../src-tauri/src/groups/delivery/tests/reads.rs "groups::delivery::tests::reads::active_reads_hold_partial_replies_and_hide_tools_after_completion"
[R082]: ../../../src-tauri/src/web.rs "web::acl_tests::queue_member_can_stop_their_own_delegated_task_and_retry_once"
[R083]: ../../../src-tauri/src/db.rs "db::tests::database_interrupts_legacy_running_attempts_after_restart"
[R084]: ../../../src-tauri/src/scheduler/tests/retired_executors.rs "scheduler::tests::retired_executors::recovery_retains_partial_outputs_and_does_not_replay_a_remote_dispatch"
[R085]: ../../../src-tauri/src/operations/update/running/tests.rs "operations::update::running::tests::normal_exit_waits_for_workers_then_restart_keeps_only_waiting_work"
[R086]: ../../../src-tauri/src/groups/run_control.rs "groups::run_control::tests::silence_deadline_ignores_heartbeats_and_rejects_superseded_warnings"
[R087]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::collaboration_ignores_mentions_inside_thoughts_and_normal_prose"
[R088]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::collaboration_review_creates_only_one_reviewer_task"
[R089]: ../../../src-tauri/src/groups/delegation.rs "groups::delegation::tests::chatbot_review_and_delegation_follow_real_completion_transactions"
[R090]: ../../../src-tauri/src/groups/rules.rs "groups::rules::tests::lost_or_self_reviewer_requires_human_without_falling_through"
[R091]: ../../../src-tauri/src/groups/delivery.rs "groups::delivery::tests::control_lines_are_isolated_and_examples_or_spoofed_fields_never_become_reports"
[R092]: ../../../src-tauri/src/groups/delivery.rs "groups::delivery::tests::explicit_pause_keeps_known_duration"
[R093]: ../../../src-tauri/src/groups/delivery/tests/reads.rs "groups::delivery::tests::reads::usage_is_latest_per_invocation_and_only_final_evidence_is_public"
[R094]: ../../../src-tauri/src/groups/delivery.rs "groups::delivery::tests::separates_real_adapter_evidence_from_final_report_after_restart_and_retry"
[R095]: ../../../src-tauri/src/groups/completion.rs "groups::completion::tests::review_rework_is_limited_per_chain_and_reuses_only_visible_context"
[R096]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::rework_inherits_original_context_and_reviews_after_rules_change"
[R097]: ../../../src-tauri/src/groups/continuation.rs "groups::continuation::tests::rework_keeps_append_order_without_repeating_frozen_notes_or_old_outputs"
[R098]: ../../../src-tauri/src/groups/rules.rs "groups::rules::tests::structured_rules_are_pinned_at_start_and_review_uses_the_first_match"
[R099]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::rules_pin_review_and_prompt_at_claim_including_cli_resume"
[R100]: ../../../src-tauri/src/groups/completion.rs "groups::completion::tests::manager_change_retires_queued_decision_and_reassignment_is_atomic"
[R101]: ../../../src-tauri/src/groups/completion.rs "groups::completion::tests::human_verdict_wins_over_queued_and_running_decisions"
[R102]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::an_administrator_decision_cannot_be_rewritten_or_replayed"
[R103]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::rules_manual_review_holds_delegation_until_one_human_decision"
[R104]: ../../../src-tauri/src/groups/rules.rs "groups::rules::tests::creator_is_the_visible_bound_owner_even_for_admin_and_desktop"
[R105]: ../../../src-tauri/src/web.rs "web::acl_tests::rules_legacy_announcement_only_creator_writes"
[R106]: ../../../src-tauri/src/web.rs "web::acl_tests::rules_web_scopes_legacy_and_structured_endpoints"
[R107]: ../../../src-tauri/src/groups/rules.rs "groups::rules::tests::archive_settings_roll_back_the_whole_rule_if_announcement_update_fails"
[R108]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::chatbot_prompt_omits_host_directory_without_losing_rules_or_task"
[R109]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::independent_task_can_read_its_own_experience_and_group_rules"
[R110]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::rules_conflict_stops_before_claim_and_rechecks_after_edit"
[R111]: ../../../src-tauri/src/groups/rules.rs "groups::rules::tests::same_workspace_keeps_independent_rules_and_legacy_announcements"
[R112]: ../../../src-tauri/src/groups/rule_files.rs "groups::rule_files::tests::exact_sibling_announcement_is_backed_up_once_without_creating_missing_directories"
[R113]: ../../../src-tauri/src/groups/rule_files.rs "groups::rule_files::tests::unrelated_group_or_one_byte_difference_never_disables_custom_content"
[R114]: ../../../src-tauri/src/groups/rule_files.rs "groups::rule_files::tests::hard_links_and_preexisting_backups_are_preserved"
[R115]: ../../../src-tauri/src/scheduler.rs "scheduler::tests::rules_exception_is_invalidated_by_changes_after_restart"
[R116]: ../../../src-tauri/src/web.rs "web::acl_tests::rules_requester_can_revise_or_cancel_but_cannot_grant_an_exception"
[R117]: ../../../src-tauri/src/groups/rules.rs "groups::rules::tests::duplicate_capture_cannot_replace_a_running_policy_and_recovery_is_fresh"
[R118]: ../../../src-tauri/src/groups/queue.rs "groups::queue::tests::permitted_and_resumed_attempts_keep_one_rework_round_ahead_of_other_work"
[R119]: ../../../src-tauri/src/web.rs "web::acl_tests::version_authorization_is_scoped_to_real_humans_across_transports"
[R120]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::concurrent_create_and_import_cannot_both_win"
[R121]: ../../../src-tauri/src/workflow/suggestions.rs "workflow::suggestions::tests::approval_gates_visibility_and_rejection_never_publishes"
[R122]: ../../../src-tauri/src/workflow/suggestions.rs "workflow::suggestions::tests::only_the_current_manager_can_suggest_and_a_newer_release_expires_the_hint"
[R123]: ../../../src-tauri/src/workflow/suggestions.rs "workflow::suggestions::tests::publication_does_not_create_a_version_and_accept_is_scoped_atomic_and_single_use"
[R124]: ../../../src-tauri/src/workflow/suggestions.rs "workflow::suggestions::tests::conflicting_versions_expire_the_suggestion_even_after_publication"
[R125]: ../../../src-tauri/src/groups/project.rs "groups::project::tests::initial_version_failure_rolls_back_the_project"
[R126]: ../../../src-tauri/src/groups/version_binding.rs "groups::version_binding::tests::original_project_initializes_once_but_system_chat_and_background_are_unchanged"
[R127]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::backfill_is_idempotent_and_never_reopens_released_projects"
[R128]: ../../../src-tauri/src/groups/version_binding.rs "groups::version_binding::tests::one_message_and_its_descendants_keep_their_version_after_reopen"
[R129]: ../../../src-tauri/src/groups/version_binding.rs "groups::version_binding::tests::duplicate_bindings_cannot_select_a_version_for_display_retry_or_release"
[R130]: ../../../src-tauri/src/groups/version_binding.rs "groups::version_binding::tests::ignored_binding_cannot_leave_an_unversioned_user_dispatch"
[R131]: ../../../src-tauri/src/groups/version_binding.rs "groups::version_binding::tests::published_or_ambiguous_versions_reject_only_executable_messages"
[R132]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::old_candidates_require_an_explicit_choice_and_history_stays_read_only"
[R133]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::selecting_a_current_version_cannot_partially_retire_other_candidates"
[R134]: ../../../src-tauri/src/workflow/git_binding.rs "workflow::git_binding::tests::linked_versions_survive_reopen_keep_scope_and_lock_after_release"
[R135]: ../../../src-tauri/src/workflow/git_binding.rs "workflow::git_binding::tests::exact_namespaces_peel_tags_and_recheck_moved_branch"
[R136]: ../../../src-tauri/src/web.rs "web::acl_tests::version_preview_rechecks_workspace_and_commit_before_saving"
[R137]: ../../../src-tauri/src/workflow/git_release/tests.rs "workflow::git_release::tests::panel_needs_explicit_actor_scoped_authorization_but_no_git_or_runner"
[R138]: ../../../src-tauri/src/web.rs "web::acl_tests::version_web_board_and_import_never_open_the_host_repository"
[R139]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::approval_is_a_single_reservation_and_not_an_execution_or_release"
[R140]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::ordered_work_waits_for_review_and_resumes_after_restart_without_replay"
[R141]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::next_and_complete_are_admin_only_and_do_not_grant_release"
[R142]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::manual_ask_is_pinned_to_the_original_requester_and_stale_release_is_ignored"
[R143]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::false_identity_unbound_member_and_parallel_targets_never_steer_planning"
[R144]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::commands_are_exclusive_final_and_not_meaningful_inside_examples_or_thoughts"
[R145]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::repeated_turns_survive_restart_and_only_matching_draft_can_be_reviewed"
[R146]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::authenticated_continuations_keep_user_notes_but_never_import_prior_agent_output"
[R147]: ../../../src-tauri/src/web.rs "web::acl_tests::version_ask_tracks_the_human_actor_and_cannot_be_approved_mid_turn"
[R148]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::conflicting_versions_cannot_publish_review_or_continue_a_draft"
[R149]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::only_the_approved_admin_response_can_create_a_draft"
[R150]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::unreviewed_draft_cannot_be_overwritten_or_trigger_delegation"
[R151]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::board_review_is_bound_to_the_current_draft_and_cancellation_expires_it"
[R152]: ../../../src-tauri/src/web.rs "web::acl_tests::version_approval_requires_content_and_never_replaces_progress"
[R153]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::a_wave_row_does_not_approve_a_roadmap_but_legacy_ready_is_compatible"
[R154]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::slash_approval_requires_explicit_human_review_and_wave_cannot_approve"
[R155]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::second_plan_gets_accepted_title_assignments_and_verdict_but_no_raw_output"
[R156]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::rejection_keeps_completed_evidence_and_only_replans_missing_tasks"
[R157]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::cap_automatic_rounds_and_wait_for_explicit_resume"
[R158]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::changing_admin_then_switching_back_does_not_revive_a_previous_plan"
[R159]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::legacy_manager_chatbot_cannot_start_or_resume_a_wave"
[R160]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::legacy_manager_chatbot_cannot_claim_or_publish_an_already_assigned_plan"
[R161]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::conflicting_versions_block_both_wave_claim_and_publication"
[R162]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::malformed_or_mixed_plan_pauses_without_partial_dispatch"
[R163]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::offline_after_claim_keeps_wave_result_and_rechecks_successor"
[R164]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::missing_successor_cannot_rollback_reviewed_delivery_or_replay_it"
[R165]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::legacy_manager_change_prevents_check_but_not_a_chatbot_worker_delivery"
[R166]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::trusted_approval_survives_reopen_and_edits_without_resetting_execution"
[R167]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::changed_roadmap_or_replaced_precheck_invalidates_final_user_authority"
[R168]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::legacy_release_with_pending_wave_cannot_start_precheck"
[R169]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::release_needs_real_precheck_and_user_approval_not_only_a_status"
[R170]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::conflicting_versions_invalidate_precheck_even_if_the_report_is_unchanged"
[R171]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::rejection_recheck_approval_and_release_are_distinct_and_bound_to_one_report"
[R172]: ../../../src-tauri/src/web.rs "web::acl_tests::version_acceptance_rejects_impersonation_and_invalidates_on_git_changes"
[R173]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::inbox_version_action_is_bound_to_a_current_report_and_own_seat"
[R174]: ../../../src-tauri/src/workflow/report.rs "workflow::report::tests::report_tracks_only_matching_evidence_and_excludes_precheck_and_its_reviews"
[R175]: ../../../src-tauri/src/groups/waiting.rs "groups::waiting::tests::only_post_release_project_work_can_be_saved_and_a_desktop_user_can_discard_it"
[R176]: ../../../src-tauri/src/groups/waiting.rs "groups::waiting::tests::requests_survive_restart_and_send_the_exact_ordered_original_once"
[R177]: ../../../src-tauri/src/groups/waiting.rs "groups::waiting::tests::an_old_read_only_version_or_rebound_login_cannot_replay_the_saved_request"
[R178]: ../../../src-tauri/src/groups/waiting.rs "groups::waiting::tests::simultaneous_confirmations_have_only_one_commit_point"
[R179]: ../../../src-tauri/src/web.rs "web::acl_tests::waiting_requests_are_private_even_from_platform_admins_and_emit_once"
[R180]: ../../../src-tauri/src/workflow/versions.rs "workflow::versions::tests::released_version_and_its_waves_cannot_be_reopened"
[R181]: ../../../src-tauri/src/workflow/acceptance/tests.rs "workflow::acceptance::tests::conflicting_versions_do_not_lend_a_released_verdict_to_the_successor"
[R182]: ../../../src-tauri/src/workflow/inheritance.rs "workflow::inheritance::tests::failed_snapshot_rolls_back_successor_and_wave_planning_sees_only_its_own_release"
[R183]: ../../../src-tauri/src/workflow/inheritance.rs "workflow::inheritance::tests::old_cli_chatbot_and_history_cannot_silently_resume_in_a_successor"
[R184]: ../../../src-tauri/src/workflow/inheritance.rs "workflow::inheritance::tests::legacy_release_import_has_source_but_no_fabricated_facts"
[R185]: ../../../src-tauri/src/workflow/inheritance.rs "workflow::inheritance::tests::frozen_release_selects_only_signed_off_same_version_facts_and_recipient"
[R186]: ../../../src-tauri/src/workflow/inheritance.rs "workflow::inheritance::tests::stale_or_unapproved_receipts_and_unrelated_versions_never_become_release_facts"
[R187]: ../../../src-tauri/src/workflow/git_release/tests.rs "workflow::git_release::tests::confirmed_git_binding_rejects_the_old_release_path"
[R188]: ../../../src-tauri/src/workflow/git_local/tests.rs "workflow::git_local::tests::preview_writes_nothing_and_only_the_approved_partial_index_reaches_the_exact_branch"
[R189]: ../../../src-tauri/src/workflow/git_release/tests.rs "workflow::git_release::tests::interrupted_publication_recovers_only_the_original_sha_without_recommitting"
[R190]: ../../../src-tauri/src/workflow/git_local/tests/workspace.rs "workflow::git_local::tests::workspace::snapshot_saves_exact_disk_bytes_including_shared_edits_and_never_updates_the_index"
[R191]: ../../../src-tauri/src/workflow/git_local/tests.rs "workflow::git_local::tests::moved_stage_wrong_commit_and_switched_branch_never_move_the_selected_reference"
[R192]: ../../../src-tauri/src/workflow/git_local/tests/agent.rs "workflow::git_local::tests::agent::status_diff_log_never_execute_filters_or_expose_untracked_contents"
[R193]: ../../../src-tauri/src/groups/git_actions/tests.rs "groups::git_actions::tests::real_diff_is_confined_to_the_original_cli_without_queue_or_version_bypass"
[R194]: ../../../src-tauri/src/workflow/git_local/tests/agent.rs "workflow::git_local::tests::agent::branch_creation_locks_authorization_and_preserves_the_checkout"
[R195]: ../../../src-tauri/src/groups/git_actions/tests.rs "groups::git_actions::tests::persisted_commit_is_reconciled_after_a_crash_without_second_write"
[R196]: ../../../src-tauri/src/groups/git_actions/tests/approval.rs "groups::git_actions::tests::approval::push_is_private_and_does_not_advance_a_remote_before_explicit_consent"
[R197]: ../../../src-tauri/src/groups/git_actions/tests/approval.rs "groups::git_actions::tests::approval::signed_off_merge_needs_a_distinct_single_use_approval"
[R198]: ../../../src-tauri/src/groups/git_actions/tests/approval.rs "groups::git_actions::tests::approval::two_simultaneous_authorizations_cannot_share_or_replay_the_same_ticket"
[R199]: ../../../src-tauri/src/groups/git_actions/tests/approval.rs "groups::git_actions::tests::approval::approval_cannot_survive_reboot_even_if_already_claimed"
[R200]: ../../../src-tauri/src/workflow/git_local/tests/agent.rs "workflow::git_local::tests::agent::protocol_is_closed_even_for_read_only_actions"
[R201]: ../../../src-tauri/src/workflow/git_local/tests/approval.rs "workflow::git_local::tests::approval::no_protocol_url_or_force"
[R202]: ../../../src-tauri/src/workflow/git_local/tests/approval.rs "workflow::git_local::tests::approval::push_is_exact_non_forced_approved_and_never_reconnected_on_recovery"
[R203]: ../../../src-tauri/src/groups/git_actions/tests.rs "groups::git_actions::tests::paused_group_failed_retry_skip_and_other_group_are_independent"
[R204]: ../../../src-tauri/src/groups/git_actions/tests/approval.rs "groups::git_actions::tests::approval::uncertain_network_boundary_never_queues_a_push_on_reboot"
[R205]: ../../../src-tauri/src/groups/git_actions/tests.rs "groups::git_actions::tests::an_unprepared_commit_must_not_retry_against_a_new_index"
[R206]: ../../../src-tauri/src/workflow/git_release/tests.rs "workflow::git_release::tests::a_second_group_sharing_the_repo_has_its_own_lock_and_preview"
[R207]: ../../../src-tauri/src/workflow/git_release/tests/workspace.rs "workflow::git_release::tests::workspace::shared_directory_has_independent_snapshots_without_changing_branch_index_or_disk"
[R208]: ../../../src-tauri/src/workflow/git_local/tests.rs "workflow::git_local::tests::a_linked_desktop_checkout_commits_only_the_registered_branch"
[R209]: ../../../src-tauri/src/workflow/git_local/tests/workspace.rs "workflow::git_local::tests::workspace::root_panel_state_is_neither_added_nor_updated_or_removed"
[R210]: ../../../src-tauri/src/groups/collaboration/evidence.rs "groups::collaboration::evidence::tests::projection_is_scoped_and_omits_secrets_private_state_and_unreviewed_results"
[R211]: ../../../src-tauri/src/scheduler/collaboration_tests.rs "scheduler::collaboration_tests::target_and_return_are_fresh_nonresumable_and_only_receive_their_own_material"
[R212]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::revoked_return_cannot_release_sensitive_channels_or_further_commands"
[R213]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::disclosure_requires_both_approvals_and_survives_only_the_bound_version"
[R214]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::both_cards_and_exactly_one_isolated_followup_survive_restart"
[R215]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::insert_failure_cannot_commit_a_foreign_message_or_half_a_card"
[R216]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::rejection_and_malformed_receipts_never_disclose_the_target_reply"
[R217]: ../../../src-tauri/src/scheduler/collaboration_tests/waiting.rs "scheduler::collaboration_tests::waiting::chat_uses_hold_even_without_a_project_queue_row_and_rejection_releases_it"
[R218]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::desktop_guide_requests_an_authorized_summary_without_a_workspace"
[R219]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::a_similar_full_name_or_an_ambiguous_name_does_not_grant_another_target"
[R220]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::controls_are_exclusive_and_never_reuse_user_or_code_examples"
[R221]: ../../../src-tauri/src/groups/collaboration/tests/depth/panel_tools.rs "groups::collaboration::tests::depth::panel_tools::target_revocation_prevents_reading_an_approved_summary"
[R222]: ../../../src-tauri/src/scheduler/collaboration_tests.rs "scheduler::collaboration_tests::isolated_turn_cannot_replace_or_read_saved_sessions"
[R223]: ../../../src-tauri/src/groups/collaboration/tests/depth.rs "groups::collaboration::tests::depth::newly_granted_or_unspecified_targets_cannot_be_added_after_the_original_message"
[R224]: ../../../src-tauri/src/groups/collaboration/tests.rs "groups::collaboration::tests::chatbot_default_responder_cannot_authorize_disclosure"
[R225]: ../../../src-tauri/src/groups/collaboration/tests/depth.rs "groups::collaboration::tests::depth::an_authorized_administrator_can_decline_forwarding_and_a_child_id_cannot_authorize_the_parent"
[R226]: ../../../src-tauri/src/groups/collaboration/tests/depth.rs "groups::collaboration::tests::depth::each_approval_returns_exactly_one_hop_without_routing_or_history_disclosure"
[R227]: ../../../src-tauri/src/scheduler/collaboration_tests/nested.rs "scheduler::collaboration_tests::nested::every_administrator_must_authorize_an_independent_return_without_route_or_raw_messages"
[R228]: ../../../src-tauri/src/scheduler/collaboration_tests/waiting.rs "scheduler::collaboration_tests::waiting::simultaneous_holds_allow_each_other_to_answer_and_never_overtake_pause"
[R229]: ../../../src-tauri/src/scheduler/collaboration_tests/waiting.rs "scheduler::collaboration_tests::waiting::hold_is_persistent_and_resumes_after_jumps_while_yield_uses_normal_fifo"
[R230]: ../../../src-tauri/src/groups/collaboration/tests/timing.rs "groups::collaboration::tests::timing::requester_cannot_select_priority_or_resubmit_unapproved_schedules"
[R231]: ../../../src-tauri/src/groups/collaboration/tests/timing.rs "groups::collaboration::tests::timing::recipient_can_schedule_once_without_counting_an_attempt_or_sending_a_result"
[R232]: ../../../src-tauri/src/scheduler/collaboration_tests/waiting.rs "scheduler::collaboration_tests::waiting::target_tiers_survive_restart_and_cannot_be_changed_by_reordering"
[R233]: ../../../src-tauri/src/groups/collaboration/tests/timing.rs "groups::collaboration::tests::timing::busy_waits_thirty_seconds_without_reissuing_a_completed_or_inflight_task"
[R234]: ../../../src-tauri/src/groups/collaboration/tests/timing.rs "groups::collaboration::tests::timing::definitive_rejection_or_pending_review_never_retries_and_legacy_defaults_to_yield"
[R235]: ../../../src-tauri/src/groups/collaboration/tests/timing.rs "groups::collaboration::tests::timing::queued_timeout_is_exact_restarts_once_then_requires_a_unique_human_ticket"
[R236]: ../../../src-tauri/src/scheduler/collaboration_tests/waiting.rs "scheduler::collaboration_tests::waiting::timer_replaces_expired_queued_work_once_then_releases_hold_for_a_manual_decision"
[R237]: ../../../src-tauri/src/scheduler/collaboration_tests/waiting.rs "scheduler::collaboration_tests::waiting::busy_retries_once_and_a_new_ticket_can_end_but_not_approve_a_request"
[R238]: ../../../src-tauri/src/groups/collaboration/tests/depth.rs "groups::collaboration::tests::depth::id_aliases_cannot_bypass_cycles_or_a_fourth_edge"
[R239]: ../../../src-tauri/src/scheduler/collaboration_tests/nested.rs "scheduler::collaboration_tests::nested::terminal_events_on_the_third_hop_release_the_original_hold_and_wake_the_neighbors"
[R240]: ../../../src-tauri/src/goals/autopilot.rs "goals::autopilot::tests::advances_auto_goals_only"
[R241]: ../../../src-tauri/src/goals/autopilot.rs "goals::autopilot::tests::respects_cooldown"
[R242]: ../../../src-tauri/src/goals/scheduler_adapter/round_tests.rs "goals::scheduler_adapter::round_tests::manual_and_automatic_rounds_share_the_same_database_reservation"
[R243]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::toggling_auto_advance_persists"
[R244]: ../../../src-tauri/src/goals/work/tests.rs "goals::work::tests::plan_only_and_adjustment_are_kept_without_dispatching"
[R245]: ../../../src-tauri/src/goals/work/tests.rs "goals::work::tests::one_worker_at_a_time_failures_require_an_explicit_retry_or_reassignment"
[R246]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::delegated_results_return_to_the_admin_and_never_complete_a_goal"
[R247]: ../../../src-tauri/src/goals/scheduler_adapter/round_tests.rs "goals::scheduler_adapter::round_tests::independent_goals_stay_unbound_while_bound_rounds_cannot_outlive_a_release"
[R248]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::only_the_current_group_version_can_be_selected_and_released_versions_do_not_resume"
[R249]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::creates_and_lists_goals_for_a_group"
[R250]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::ordinary_member_cannot_manage"
[R251]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::platform_admin_and_group_owner_can_manage"
[R252]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::active_project_only_and_legacy_histories_may_be_read_or_terminated"
[R253]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::no_default_cap_and_no_immediate_completion"
[R254]: ../../../src-tauri/src/goals/mod.rs "goals::tests::all_legacy_caps_only_pause_and_human_confirmation_resets_the_interval"
[R255]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::explicit_reminders_restart_the_interval_and_preserve_total_usage"
[R256]: ../../../src-tauri/src/goals/driver.rs "goals::driver::tests::parses_explicit_verdict_markers"
[R257]: ../../../src-tauri/src/goals/driver.rs "goals::driver::tests::rejects_ambiguous_examples_and_quoted_results"
[R258]: ../../../src-tauri/src/goals/runtime.rs "goals::runtime::tests::tick_persists_round_and_pauses_without_evidence"
[R259]: ../../../src-tauri/src/scheduler/goal_tests.rs "scheduler::goal_tests::goal_rejects_chat_examples_thoughts_and_missing_evidence"
[R260]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::at_most_one_active_or_waiting_goal"
[R261]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::concurrent_starts_have_one_winner_and_independent_groups_do_not_conflict"
[R262]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::picks_admin_agent_as_driver"
[R263]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::chatbot_manager_cannot_drive_a_goal_through_a_legacy_admin_reference"
[R264]: ../../../src-tauri/src/scheduler/goal_tests.rs "scheduler::goal_tests::replaced_manager_cannot_submit_a_result_after_being_restored"
[R265]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::hidden_or_system_locked_members_never_appear_in_the_assignment_roster"
[R266]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::per_round_approval_cannot_be_bypassed_by_further_delegation_or_replayed_after_restart"
[R267]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::low_priority_defers_the_worker_and_user_jump_can_override_it"
[R268]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::corrupt_goal_priority_cannot_block_unrelated_work_or_reorder_the_queue"
[R269]: ../../../src-tauri/src/goals/mod.rs "goals::tests::only_valid_evidence_can_open_acceptance"
[R270]: ../../../src-tauri/src/scheduler/goal_tests.rs "scheduler::goal_tests::goal_requires_the_same_environment_and_review_before_human_acceptance"
[R271]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::evidence_requires_one_fresh_human_acceptance_after_every_return"
[R272]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::goal_inbox_binds_each_decision_and_does_not_replay_on_restart"
[R273]: ../../../src-tauri/src/goals/changes/tests.rs "goals::changes::tests::normal_chat_cannot_be_used_to_approve_a_round_or_to_turn_on_automatic_billing"
[R274]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::failed_execution_requires_explicit_retry_or_reassignment_and_never_leaks_diagnostics"
[R275]: ../../../src-tauri/src/scheduler/goal_tests/delegation.rs "scheduler::goal_tests::delegation::removed_worker_never_runs_and_a_changed_manager_never_inherits_an_old_receipt"
[R276]: ../../../src-tauri/src/scheduler/goal_tests/changes.rs "scheduler::goal_tests::changes::manager_chat_creates_only_a_proposal_until_a_human_confirms"
[R277]: ../../../src-tauri/src/scheduler/goal_tests/changes.rs "scheduler::goal_tests::changes::mentions_relay_quotes_and_previous_turns_do_not_authorize_a_change"
[R278]: ../../../src-tauri/src/scheduler/goal_tests/changes.rs "scheduler::goal_tests::changes::automatic_rounds_wait_for_a_proposal_but_ordinary_chat_is_never_held"
[R279]: ../../../src-tauri/src/goals/changes/tests.rs "goals::changes::tests::confirmed_changes_retire_stale_acceptance_but_keep_evidence_and_updated_criteria"
[R280]: ../../../src-tauri/src/scheduler/goal_tests/changes.rs "scheduler::goal_tests::changes::manager_proposals_cannot_bypass_group_review_or_expose_the_request_id"
[R281]: ../../../src-tauri/src/goals/changes/tests.rs "goals::changes::tests::only_the_sender_can_apply_the_proposed_revision"
[R282]: ../../../src-tauri/src/goals/changes/tests.rs "goals::changes::tests::changing_a_plan_cannot_replace_explicit_round_approval"
[R283]: ../../../src-tauri/src/goals/service/tests.rs "goals::service::tests::lifecycle_persists_status_and_rounds"
[R284]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::old_terminal_rows_keep_their_reason_and_pending_approval_survives_restart"
[R285]: ../../../src-tauri/src/goals/work/tests.rs "goals::work::tests::a_planned_task_is_cancelled_on_cold_start_and_resume_only_authorizes_new_planning"
[R286]: ../../../src-tauri/src/scheduler/goal_tests.rs "scheduler::goal_tests::damaged_goal_records_never_block_other_tasks_or_replay_after_restart"
[R287]: ../../../src-tauri/src/goals/service/tests/lifecycle.rs "goals::service::tests::lifecycle::original_activation_is_invalid_after_restart_pause_resume_or_abort"
[R288]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::returning_to_a_version_preserves_its_session_after_restart_and_model_or_role_change"
[R289]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::switching_workspace_or_executable_away_and_back_cannot_restore_an_old_cli"
[R290]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::outgoing_handoff_cannot_poison_a_previous_session_while_isolated_input_keeps_it"
[R291]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::session_retry_requires_an_explicit_missing_error_before_any_effect"
[R292]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::a_member_can_ask_only_their_own_administrator_and_changes_survive_reopening"
[R293]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::new_manager_cannot_promote_their_old_private_notes_and_panel_keeps_legacy_search"
[R294]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::an_independent_review_may_approve_but_never_seize_the_administrators_authority"
[R295]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::manager_identity_rechecked_on_prompt_and_on_approved_knowledge_write"
[R296]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::manager_identity_rejects_legacy_bot_knowledge_maintenance_before_dispatch"
[R297]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::command_is_one_object_on_one_line_and_an_id_cannot_select_another_target"
[R298]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::approvals_use_the_original_output_recheck_membership_and_publish_at_most_once"
[R299]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::publish_checks_the_actual_approved_final_not_caller_supplied_text"
[R300]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::strict_single_request_and_canonical_identity"
[R301]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::active_member_only_and_every_fetch_rechecks_identity_scope_and_version"
[R302]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::only_prior_user_roots_of_this_version_are_visible_in_reverse_order"
[R303]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::readers_can_page_past_the_default_window_and_very_long_utf8_fields"
[R304]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::bounded_keyword_lookup_skips_private_same_path_and_unpublished_entries"
[R305]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::publishing_binds_public_knowledge_to_approved_content_across_manager_changes"
[R306]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::manager_identity_does_not_restrict_a_chatbots_explicit_project_lookup"
[R307]: ../../../src-tauri/src/groups/knowledge/tests/reads.rs "groups::knowledge::tests::reads::panel_context_permission_is_bound_to_one_member_and_one_grant"
[R308]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::granting_a_chat_cannot_be_used_as_a_cross_group_or_outdated_edit"
[R309]: ../../../src-tauri/src/accounts/web_setup/tests.rs "accounts::web_setup::tests::password_sources_bootstrap_once_and_do_not_recover_existing_accounts"
[R310]: ../../../src-tauri/src/accounts/web_setup/tests.rs "accounts::web_setup::tests::pending_bootstrap_can_be_finished_by_deployment_credentials"
[R311]: ../../../src-tauri/src/accounts/auth.rs "accounts::auth::tests::fresh_and_legacy_default_accounts_are_locked_until_bootstrapped"
[R312]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::registration_checks_setup_and_conflicts_and_rolls_back_account_on_partial_failure"
[R313]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::web_session_registration_is_atomic_with_invite_consumption"
[R314]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::registration_races_another_signup_an_existing_login_and_revocation"
[R315]: ../../../src-tauri/src/web.rs "web::acl_tests::user_without_membership_is_denied_group_access"
[R316]: ../../../src-tauri/src/web.rs "web::acl_tests::version_board_does_not_disclose_uninvited_projects_in_the_same_folder"
[R317]: ../../../src-tauri/src/web/acl_tests/server_permissions.rs "web::acl_tests::server_permissions::runtime_settings_are_readable_but_only_platform_admin_can_write"
[R318]: ../../../src-tauri/src/web/acl_tests/server_permissions.rs "web::acl_tests::server_permissions::only_platform_admin_can_change_the_shared_model"
[R319]: ../../../src-tauri/src/web/acl_tests/server_permissions.rs "web::acl_tests::server_permissions::only_platform_admin_can_create_server_directories"
[R320]: ../../../src-tauri/src/web/acl_tests/server_permissions.rs "web::acl_tests::server_permissions::only_platform_admin_can_list_server_directories"
[R321]: ../../../src-tauri/src/web/acl_tests/server_permissions.rs "web::acl_tests::server_permissions::workspace_permission_precedes_member_lookup_and_validation"
[R322]: ../../../src-tauri/src/web/acl_tests/sessions/member_catalog.rs "web::acl_tests::sessions::member_catalog::member_catalog_rechecks_server_configuration_and_permission_after_fetch"
[R323]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::link_and_code_share_one_permanent_grant_but_legacy_deadlines_remain"
[R324]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::two_codes_cannot_create_duplicate_membership_for_the_same_login"
[R325]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::ignored_consume_rolls_back_membership"
[R326]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::revoked_member_stays_hidden_and_reactivation_does_not_revive_code"
[R327]: ../../../src-tauri/src/web.rs "web::acl_tests::invite_admin_revokes_only_the_matching_slot_and_only_once"
[R328]: ../../../src-tauri/src/web.rs "web::acl_tests::delivery_uses_the_runs_owning_group_and_follows_removal"
[R329]: ../../../src-tauri/src/groups/queue_access/chat.rs "groups::queue_access::chat::another_chat_member_cannot_stop_or_retry_the_request"
[R330]: ../../../src-tauri/src/web.rs "web::acl_tests::queue_web_validates_path_membership_and_scope_before_writing"
[R331]: ../../../src-tauri/src/web/acl_tests/legacy_pm.rs "web::acl_tests::legacy_pm::same_group_member_cannot_modify_any_project_object"
[R332]: ../../../src-tauri/src/accounts/invites/tests.rs "accounts::invites::tests::only_admin_can_issue_for_active_unbound_user_in_matching_group"
[R333]: ../../../src-tauri/src/accounts/events.rs "accounts::events::tests::a_connection_uses_current_membership_and_does_not_forward_unknown_scopes"
[R334]: ../../../src-tauri/src/accounts/auth.rs "accounts::auth::tests::web_session_signatures_are_distinct_even_with_identical_expiry"
[R335]: ../../../src-tauri/src/web/acl_tests/sessions.rs "web::acl_tests::sessions::web_session_tracks_only_latest_success_per_user_after_reopen"
[R336]: ../../../src-tauri/src/web/acl_tests/sessions.rs "web::acl_tests::sessions::web_session_http_and_handshake_require_the_latest_signed_token"
[R337]: ../../../src-tauri/src/web/acl_tests/sessions.rs "web::acl_tests::sessions::web_session_queued_event_is_not_sent_after_persisted_rotation"
[R338]: ../../../src-tauri/src/web/acl_tests/sessions.rs "web::acl_tests::sessions::web_session_idle_tabs_close_and_late_upgrade_never_gets_a_snapshot"
[R339]: ../../../src-tauri/src/web/acl_tests/sessions/account_management.rs "web::acl_tests::sessions::account_management::account_list_is_admin_only_and_exposes_only_public_fields"
[R340]: ../../../src-tauri/src/web/acl_tests/sessions/account_management.rs "web::acl_tests::sessions::account_management::admin_target_and_password_rules_precede_any_change"
[R341]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/enabled.rs "web::acl_tests::sessions::account_management::enabled::enabled_route_requires_an_active_admin_and_another_existing_user"
[R342]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/enabled.rs "web::acl_tests::sessions::account_management::enabled::enabling_preserves_a_membership_revocation_and_requires_a_new_session"
[R343]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/enabled.rs "web::acl_tests::sessions::account_management::enabled::enabled_state_persists_and_password_reset_never_restores_access"
[R344]: ../../../src-tauri/src/web/acl_tests/sessions/account_management.rs "web::acl_tests::sessions::account_management::logout_closes_idle_socket_and_late_traffic_cannot_change_new_presence"
[R345]: ../../../src-tauri/src/web/acl_tests/sessions/account_management.rs "web::acl_tests::sessions::account_management::forced_logout_clears_http_presence_and_revokes_even_offline_credentials"
[R346]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/deletion.rs "web::acl_tests::sessions::account_management::deletion::delete_disabled_account_is_final_and_preserves_attribution"
[R347]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/deletion.rs "web::acl_tests::sessions::account_management::deletion::confirmation_and_last_usable_admin_are_required"
[R348]: ../../../src-tauri/src/scheduler/member_removal_tests.rs "scheduler::member_removal_tests::two_writers_either_claim_before_removal_or_cancel_without_starting"
[R349]: ../../../src-tauri/src/scheduler/member_removal_tests.rs "scheduler::member_removal_tests::removal_only_cancels_that_members_waiting_work_in_one_group"
[R350]: ../../../src-tauri/src/scheduler/member_removal_tests.rs "scheduler::member_removal_tests::cancellation_failure_rolls_back_membership_and_every_waiting_task"
[R351]: ../../../src-tauri/src/scheduler/member_removal_tests.rs "scheduler::member_removal_tests::queued_delegates_and_late_children_use_the_original_requester"
[R352]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/deletion.rs "web::acl_tests::sessions::account_management::deletion::self_close_keeps_running_work_and_rolls_back_on_revocation_failure"
[R353]: ../../../src-tauri/src/web/acl_tests/sessions/account_management/enabled.rs "web::acl_tests::sessions::account_management::enabled::disabling_and_reenabling_cancel_waiters_atomically_and_wake_after_commit"
[R354]: ../../../src-tauri/src/scheduler/member_removal_tests/disabled_account.rs "scheduler::member_removal_tests::disabled_account::cancellation_error_rolls_back_account_and_every_group"
[R355]: ../../../src-tauri/src/web/acl_tests/sessions/account_management.rs "web::acl_tests::sessions::account_management::reset_and_self_change_both_preserve_active_sessions"
[R356]: ../../../src-tauri/src/web/acl_tests/sessions/profile.rs "web::acl_tests::sessions::profile::web_profile_is_personal_and_persistent_after_reopen"
[R357]: ../../../src-tauri/src/web/acl_tests/sessions/profile.rs "web::acl_tests::sessions::profile::web_profile_never_crosses_groups_or_membership_lifetimes"
[R358]: ../../../src-tauri/src/web/acl_tests/sessions/leave.rs "web::acl_tests::sessions::leave::leave_preserves_account_history_running_work_and_other_groups"
[R359]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::personal_runs_are_private_paginated_and_totalled_across_pages"
[R360]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::personal_runs_reject_identity_parameters_bad_paging_and_stale_tokens"
[R361]: ../../../src-tauri/src/web/acl_tests/sessions/group_profiles.rs "web::acl_tests::sessions::group_profiles::group_profiles_preserve_history_and_avatar_scope_across_reopen"
[R362]: ../../../src-tauri/src/web/acl_tests/sessions/group_profiles.rs "web::acl_tests::sessions::group_profiles::group_profiles_reject_bad_fields_and_roll_back_ignored_writes"
[R363]: ../../../src-tauri/src/groups/workspace/tests.rs "groups::workspace::tests::project_workspace_rebases_explicit_paths_preserving_implicit_defaults_and_other_groups"
[R364]: ../../../src-tauri/src/groups/workspace/tests.rs "groups::workspace::tests::project_workspace_switch_refuses_silent_trigger_rewrites"
[R365]: ../../../src-tauri/src/groups/workspace/tests.rs "groups::workspace::tests::project_workspace_switch_and_restart_use_the_new_directory_for_every_profile"
[R366]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::project_lead_must_be_an_active_cli_in_this_group"
[R367]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::reassignment_rolls_back_if_activation_fails"
[R368]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::historical_remote_records_cannot_take_over_as_local_responders"
[R369]: ../../../src-tauri/src/web/acl_tests/sessions/lifecycle.rs "web::acl_tests::sessions::lifecycle::lifecycle_creator_or_platform_admin_only_and_no_system_group"
[R370]: ../../../src-tauri/src/web/acl_tests/sessions/lifecycle.rs "web::acl_tests::sessions::lifecycle::lifecycle_signals_only_after_a_successful_commit_and_never_replays_cancelled_runs"
[R371]: ../../../src-tauri/src/groups/deletion/tests.rs "groups::deletion::tests::deletion_requires_a_fresh_explicit_confirmation_even_for_idle_archived_projects"
[R372]: ../../../src-tauri/src/web/acl_tests/sessions/deletion.rs "web::acl_tests::sessions::deletion::deletion_previews_cannot_transfer_to_creator_or_survive_changed_tasks"
[R373]: ../../../src-tauri/src/web/acl_tests/archive_history.rs "web::acl_tests::archive_history::archived_history_versions_reveal_no_live_repository_and_preserve_old_roadmaps"
[R374]: ../../../src-tauri/src/web/acl_tests/archive_history.rs "web::acl_tests::archive_history::archived_history_only_group_readers_can_access_and_no_manager_can_abort"
[R375]: ../../../src-tauri/src/web.rs "web::acl_tests::archive_settings_web_preserves_history_and_fails_before_directory_or_migration_work"
[R376]: ../../../src-tauri/src/web/acl_tests/archive_controls.rs "web::acl_tests::archive_controls::archived_controls_reject_legacy_cancel_retry_and_human_review"
[R377]: ../../../src-tauri/src/web/acl_tests/archive_controls.rs "web::acl_tests::archive_controls::archived_controls_reject_queue_actions_even_when_legacy_work_is_still_pending"
[R378]: ../../../src-tauri/src/workflow/wave/tests.rs "workflow::wave::tests::archive_work_locks_a_wave_to_its_own_group_and_prevents_replay"
[R379]: ../../../src-tauri/src/groups/archive_work/tests.rs "groups::archive_work::tests::active_goal_generations_and_prior_archive_leftovers_require_a_new_snapshot"
[R380]: ../../../src-tauri/src/web/acl_tests/sessions/lifecycle.rs "web::acl_tests::sessions::lifecycle::lifecycle_approval_binds_session_group_direction_state_and_exact_work"
[R381]: ../../../src-tauri/src/groups/archive_work/tests.rs "groups::archive_work::tests::cancellation_failure_never_partially_retires_a_goal_or_its_group"
[R382]: ../../../src-tauri/src/groups/archive_work/tests.rs "groups::archive_work::tests::cancels_local_live_work_closes_pending_decisions_and_ignores_late_callbacks"
[R383]: ../../../src-tauri/src/web/acl_tests/sessions/deletion.rs "web::acl_tests::sessions::deletion::deletion_rollback_keeps_running_work_and_success_signals_only_this_group"
[R384]: ../../../src-tauri/src/groups/deletion/records/tests.rs "groups::deletion::records::tests::only_owned_records_are_purged_even_in_a_database_without_cascades"
[R385]: ../../../src-tauri/src/groups/deletion/settings/tests.rs "groups::deletion::settings::tests::settings_purge_resolves_exact_ownership_even_with_shared_path_and_metacharacters"
[R386]: ../../../src-tauri/src/groups/deletion/settings/tests.rs "groups::deletion::settings::tests::silently_ignored_setting_removal_rolls_back_the_project_cleanup"
[R387]: ../../../src-tauri/src/groups/deletion/records/tests.rs "groups::deletion::records::tests::full_retention_includes_every_entry_beyond_the_search_limit"
[R388]: ../../../src-tauri/src/groups/deletion/records/tests.rs "groups::deletion::records::tests::knowledge_collision_and_ignored_deletes_roll_back_all_rows"
[R389]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::a_switch_retires_all_sessions_and_rebases_members_without_touching_either_directory"
[R390]: ../../../src-tauri/src/groups/workspace_memory/tests.rs "groups::workspace_memory::tests::web_workspace_switch_never_collects_the_servers_desktop_notes"
[R391]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::failed_workspace_invalidation_rolls_back_the_path_update"
[R392]: ../../../src-tauri/src/groups/workspace/tests.rs "groups::workspace::tests::project_workspace_rejects_links_in_either_tree_even_when_destination_is_missing"
[R393]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::a_project_change_records_one_public_transfer_per_term_even_after_restart"
[R394]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::a_silent_handoff_failure_leaves_the_current_admin_in_office"
[R395]: ../../../src-tauri/src/scheduler/cli_session_tests.rs "scheduler::cli_session_tests::manager_handoff_is_bound_to_the_first_direct_dispatch_of_a_single_term"
[R396]: ../../../src-tauri/src/groups/admin/report/tests.rs "groups::admin::report::tests::only_verifiable_current_version_and_public_goal_counts_reach_the_card"
[R397]: ../../../src-tauri/src/groups/admin/report/tests.rs "groups::admin::report::tests::confirmed_reviews_are_distinct_from_delivery_and_unresolved_queue_entries"
[R398]: ../../../src-tauri/src/groups/admin/report/tests.rs "groups::admin::report::tests::private_request_children_do_not_become_public_queue_counts"
[R399]: ../../../src-tauri/src/groups/admin/report/tests.rs "groups::admin::report::tests::foreign_and_private_tasks_or_unverified_approvals_are_not_announced"
[R400]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::purge_cannot_clear_the_project_administrator"
[R401]: ../../../src-tauri/src/web.rs "web::acl_tests::project_administrator_is_required_and_cannot_be_removed_from_another_group"
[R402]: ../../../src-tauri/src/agents/worker_profile/tests.rs "agents::worker_profile::tests::same_cli_profiles_survive_reopen_without_touching_credentials"
[R403]: ../../../src-tauri/src/scheduler/cli_session_tests/worker_prompts.rs "scheduler::cli_session_tests::worker_prompts::cli_same_adapter_profiles_are_private_and_follow_the_owner_on_resume"
[R404]: ../../../src-tauri/src/agents/adapters/session_tests/limits.rs "agents::adapters::session_tests::limits::limits_survive_each_login_model_effort_and_resume"
[R405]: ../../../src-tauri/src/agents/worker_profile/tests.rs "agents::worker_profile::tests::ignored_prompt_write_rolls_back_name_and_role"
[R406]: ../../../src-tauri/src/agents/cli_switch/tests.rs "agents::cli_switch::tests::a_real_switch_resets_only_one_local_tool_and_survives_reopen"
[R407]: ../../../src-tauri/src/web/acl_tests/sessions/model_choice.rs "web::acl_tests::sessions::model_choice::model_choice_chatbot_and_manual_cli_creation_roundtrip"
[R408]: ../../../src-tauri/src/web/acl_tests/sessions/panel_tools.rs "web::acl_tests::sessions::panel_tools::panel_tools_are_admin_only_and_require_an_idle_member_for_updates"
[R409]: ../../../src-tauri/src/web/acl_tests/sessions/model_choice.rs "web::acl_tests::sessions::model_choice::model_choice_is_atomic_private_and_preserves_sessions_on_save_and_clear"
[R410]: ../../../src-tauri/src/scheduler/cli_session_tests/switching.rs "scheduler::cli_session_tests::switching::switching_back_after_restart_never_restores_an_old_snapshot_or_affects_a_peer"
[R411]: ../../../src-tauri/src/scheduler/cli_session_tests/switching.rs "scheduler::cli_session_tests::switching::ignored_session_deletion_or_retirement_rolls_back_the_cli_switch"
[R412]: ../../../src-tauri/src/scheduler/member_removal_tests/retiring.rs "scheduler::member_removal_tests::retiring::retiring_an_agent_drains_one_active_task_and_excludes_new_work"
[R413]: ../../../src-tauri/src/scheduler/member_removal_tests/retiring.rs "scheduler::member_removal_tests::retiring::recovery_and_failure_both_finalize_pending_agent_removals"
[R414]: ../../../src-tauri/src/scheduler/member_removal_tests/retiring.rs "scheduler::member_removal_tests::retiring::ignored_retirement_or_cancellation_rolls_back_the_entire_request"
[R415]: ../../../src-tauri/src/scheduler/member_removal_tests/retiring.rs "scheduler::member_removal_tests::retiring::legacy_overlapping_workers_must_all_finish_before_retirement"
[R416]: ../../../src-tauri/src/web/acl_tests/sessions/adapter_scope.rs "web::acl_tests::sessions::adapter_scope::adapter_scope_desktop_executable_matches_a_builtin_candidate"
[R417]: ../../../src-tauri/src/web/acl_tests/sessions/adapter_scope.rs "web::acl_tests::sessions::adapter_scope::adapter_scope_rejects_remote_credentials_mixed_fields_and_custom_tools_before_creation"
[R418]: ../../../src-tauri/src/web/acl_tests/sessions/adapter_scope.rs "web::acl_tests::sessions::adapter_scope::adapter_scope_blocks_historical_members_without_fallback_or_losing_history"
[R419]: ../../../src-tauri/src/web/acl_tests/sessions/member_catalog.rs "web::acl_tests::sessions::member_catalog::member_catalog_requires_admin_exact_worker_and_explicit_adapter"
[R420]: ../../../src-tauri/src/agents/member_catalog/http.rs "agents::member_catalog::http::tests::unresponsive_loopback_does_not_block_catalog_fallback"
[R421]: ../../../src-tauri/src/agents/member_catalog/tests.rs "agents::member_catalog::tests::candidates_are_bounded_and_normalized_without_touching_drafts"
[R422]: ../../../src-tauri/src/web/acl_tests/sessions/model_choice.rs "web::acl_tests::sessions::model_choice::model_choice_rejects_unsupported_adapters_and_detects_corrupt_storage"
[R423]: ../../../src-tauri/src/web/acl_tests/sessions/availability.rs "web::acl_tests::sessions::availability::availability_gate_chatbot_rechecks_real_configuration_without_contacting_provider"
[R424]: ../../../src-tauri/src/scheduler/tests/availability.rs "scheduler::tests::availability::preflight_removed_or_foreign_tool_cannot_start_a_queued_task"
[R425]: ../../../src-tauri/src/agents/adapters/chatbot.rs "agents::adapters::chatbot::tests::explicit_model_is_never_replaced_by_a_provider_default"
[R426]: ../../../src-tauri/src/scheduler/cli_session_tests/effort.rs "scheduler::cli_session_tests::effort::a_missing_session_rebuilds_with_the_same_effort_and_a_model_error_never_retries"
[R427]: ../../../src-tauri/src/agents/adapters/session_tests/models.rs "agents::adapters::session_tests::models::manual_model_prevents_an_openclaw_failure_from_becoming_a_successful_response"
[R428]: ../../../src-tauri/src/scheduler/goal_tests.rs "scheduler::goal_tests::chatbot_manager_cannot_claim_or_publish_legacy_goal_work"
[R429]: ../../../src-tauri/src/groups/admin.rs "groups::admin::tests::chat_responder_remains_optional"
[R430]: ../../../src-tauri/src/agents/adapters/chatbot.rs "agents::adapters::chatbot::tests::chat_messages_build_multi_turn_with_roles"
[R431]: ../../../src-tauri/src/groups/knowledge/tests.rs "groups::knowledge::tests::manager_identity_does_not_exclude_an_independent_chatbot_reviewer"
[R432]: ../../../src-tauri/src/agents/adapters/chatbot.rs "agents::adapters::chatbot::tests::api_url_validation_requires_http_scheme"
[R433]: ../../../src-tauri/src/agents/adapters/chatbot.rs "agents::adapters::chatbot::tests::completion_urls_add_v1_fallback_only_when_missing"
[R434]: ../../../src-tauri/src/agents/adapters/chatbot.rs "agents::adapters::chatbot::tests::provider_urls"
[R435]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::only_eligible_turns_load_external_material"
[R436]: ../../../src-tauri/src/groups/git_actions/tests.rs "groups::git_actions::tests::only_authenticated_owner_to_active_local_cli_admits_a_single_final_command"
[R437]: ../../../src-tauri/src/agents/panel_tools/tests.rs "agents::panel_tools::tests::bots_never_receive_a_panel_git_grant"
[R438]: ../../../src-tauri/src/scheduler.rs "scheduler::conversation_context_tests::retired_marketing_never_expands_even_a_registered_snapshot"
[R439]: ../../../src-tauri/src/scheduler/tests/retirement.rs "scheduler::tests::retirement::retired_marketing_queued_writer_and_legacy_retries_never_reach_output"
[R440]: ../../../src-tauri/src/scheduler/tests/retirement.rs "scheduler::tests::retirement::retired_marketing_restart_keeps_history_and_releases_regular_queue"
[R441]: ../../../src-tauri/src/groups/scene/tests.rs "groups::scene::tests::scene_local_creator_protects_shared_workspaces_and_restores_after_restart"
[R442]: ../../../src-tauri/src/groups/delegation.rs "groups::delegation::tests::scene_delegations_follow_real_edges_and_survive_restart"
[R443]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::scene_history_counts_older_receipts_and_keeps_the_cursor_stable"
[R444]: ../../../src-tauri/src/web/acl_tests/sessions/group_profiles.rs "web::acl_tests::sessions::group_profiles::scene_history_is_group_scoped_even_after_the_viewer_leaves"
[R445]: ../../../src-tauri/src/web/acl_tests/sessions/group_profiles.rs "web::acl_tests::sessions::group_profiles::scene_configuration_requires_the_current_creator_even_for_admin"
[R446]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_monitor_rejects_members_and_uses_actual_terminal_results"
[R447]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_monitor_paging_is_stable_and_counts_groups_separately"
[R448]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_monitor_profiles_use_historical_receipts_only"
[R449]: ../../../src-tauri/src/agents/adapters/evidence.rs "agents::adapters::evidence::tests::explicit_cost_is_independent_of_token_and_message_content"
[R450]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_monitor_sums_estimates_without_billing_duplicates_or_private_reports"
[R451]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::monitor_trace_reuses_request_boundary_and_never_returns_raw_events"
[R452]: ../../../src-tauri/src/operations/host.rs "operations::host::tests::system_counters_require_two_consistent_samples"
[R453]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_monitor_host_is_admin_only_and_does_not_return_device_identifiers"
[R454]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_monitor_runtime_counts_current_users_only_and_limits_cli_details"
[R455]: ../../../src-tauri/src/operations/host.rs "operations::host::tests::alert_thresholds_include_exact_matches_without_treating_unknowns_as_zero"
[R456]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::monitor_alerts_are_admin_only_persist_thresholds_and_never_stop_tasks"
[R457]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_log_search_uses_visible_text_and_pins_history_across_new_writes"
[R458]: ../../../src-tauri/src/operations/logger/search/export.rs "operations::logger::search::export::tests::native_log_export_is_filtered_complete_and_never_overwrites"
[R459]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::log_cleanup_rolls_back_if_any_delete_or_receipt_is_ignored"
[R460]: ../../../src-tauri/src/operations/logger.rs "operations::logger::tests::platform_log_privacy_applies_to_storage_old_rows_and_filters"
[R461]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::platform_log_privacy_redacts_legacy_text_and_rejects_revoked_sessions"
[R462]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::notifications_isolate_accounts_and_only_mark_the_seen_snapshot"
[R463]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::notification_mentions_only_follow_the_current_seat_and_actual_message"
[R464]: ../../../src-tauri/src/operations/notifications/desktop.rs "operations::notifications::desktop::tests::desktop_signal_accepts_no_content_and_limits_repeats"
[R465]: ../../../src-tauri/src/workflow/ask.rs "workflow::ask::tests::question_notice_is_personal_and_expires_on_reply_or_draft"
[R466]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::login_expired_is_bound_to_a_single_failed_attempt"
[R467]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::notification_target_rechecks_authority_and_projects_only_the_visible_answer"
[R468]: ../../../src-tauri/src/web/acl_tests/sessions/personal_runs.rs "web::acl_tests::sessions::personal_runs::notification_manual_review_follows_permission_and_accepts_only_one_decision"
[R469]: ../../../src-tauri/src/operations/update/tests.rs "operations::update::tests::explicit_local_checks_never_download_the_installer"
[R470]: ../../../src-tauri/src/operations/update/tests.rs "operations::update::tests::official_release_uses_only_the_matching_uploaded_asset"
[R471]: ../../../src-tauri/src/operations/update/package/tests.rs "operations::update::package::tests::binds_offer_and_rechecks_one_time_install_path"
[R472]: ../../../src-tauri/src/operations/update/package/tests.rs "operations::update::package::tests::reject_changed_bytes_replaced_offer_and_bad_digest"
[R473]: ../../../src-tauri/src/operations/update/appimage/tests.rs "operations::update::appimage::tests::reject_modified_package_then_swap_verified_image_and_reopen_db"
[R474]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::update_reopens_the_same_desktop_identity_and_decrypts_its_member_configuration"
[R475]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::checkpoint_includes_wal_and_releases_the_write_lock_after_failure"
[R476]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::restore_existing_database_through_sqlite_and_verify_rows"
[R477]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::failed_install_rolls_back_partial_program_and_key"
[R478]: ../../../src-tauri/src/operations/update/running/tests.rs "operations::update::running::tests::approval_keeps_waiting_tasks_and_waits_for_worker_exit"
[R479]: ../../../src-tauri/src/operations/update/running/tests.rs "operations::update::running::tests::lingering_process_blocks_install_and_no_running_tasks_need_no_approval"
[R480]: ../../../src-tauri/src/operations/update/running/tests.rs "operations::update::running::tests::refusing_or_changing_the_snapshot_cannot_stop_a_worker"
[R481]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::checkpoint_denies_incomplete_or_modified_backups"
[R482]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::handles_missing_program_after_false_success"
[R483]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::refuse_damaged_checkpoint_before_install_or_rollback"
[R484]: ../../../src-tauri/src/operations/update/checkpoint/tests.rs "operations::update::checkpoint::tests::require_updated_program_and_original_data_even_after_success_exit"
[R485]: ../../../src-tauri/src/plugins/extension_host.rs "plugins::extension_host::tests::plugin_installs_extension_host_service"
[R486]: ../../../src-tauri/src/operations/desktop/close.rs "operations::desktop::close::tests::closing_never_hides_without_a_tray_or_bypasses_explicit_exit"
[R487]: ../../../src-tauri/src/operations/desktop/close.rs "operations::desktop::close::tests::preference_is_local_resettable_and_fails_safe"
[R488]: ../../../src-tauri/src/operations/desktop/autostart.rs "operations::desktop::autostart::tests::windows_quotes_the_executable_and_never_adopts_custom_values"
[R489]: ../../../src-tauri/src/operations/desktop/autostart.rs "operations::desktop::autostart::tests::linux_login_is_opt_in_idempotent_and_preserves_foreign_entries"
[R490]: ../../../src-tauri/src/operations/desktop/instance.rs "operations::desktop::instance::tests::only_one_scheduler_but_isolated_profiles_can_run_in_parallel"
[V001]: ../../../src/scene/sceneModel.test.ts "sceneStateForRun maps调度状态到场景状态"
[V002]: ../../../src/scene/activity.test.ts "scene activity keeps the actual running phase over queued and pending work, without mutating the feed"
[V003]: ../../../src/scene/SceneFlow.test.tsx "scene collaboration draws only dispatch-backed arrows and reuses the public handoff and agreement cards"
[V004]: ../../../src/scene/SceneFlow.test.tsx "scene collaboration discards wrong groups, broken edges and ambiguous cards"
[V005]: ../../../src/observability/report.test.tsx "platform report keeps undecided outcomes and missing measurements separate"
[V006]: ../../../src/observability/report.test.tsx "platform report uses local midnight boundaries, Monday weeks and an inclusive final date"
[V007]: ../../../src/notifications/alarms.test.ts "one alert per metric until an observed recovery, even across a missing sample"
[V008]: ../../../src/notifications/alarms.test.ts "partial usage can trigger an alert but cannot establish a recovery"
[V009]: ../../../src/observability/logSearch.test.ts "refreshes only the latest page, drops late results and retries after an error"
[V010]: ../../../src/notifications/system.test.ts "web never requests a native notification and the desktop sends no data"
[V011]: ../../../src/notifications/chime.test.ts "creates sound only after activation, closes once and never queues suspended alerts"
[V012]: ../../../src/notifications/chime.test.ts "missing or denied audio does not block notifications"
[V013]: ../../../src/notifications/signals.test.ts "baselines independently and coalesces new unread items across both sources"
[V014]: ../../../src/settings/updateDiscovery.test.ts "does not check on web, and only suppresses the exact ignored version on desktop"
[V015]: ../../../src/settings/updateDiscovery.test.ts "only hands the confirmed verified package to the installer"
[V016]: ../../../src/settings/appearance.test.ts "BR-373 appearance preferences keeps explicit choices and groups legacy palettes by brightness"
[V017]: ../../../src/chat/markdownLite.test.ts "preserves code as text and keeps markup out of generated attributes"
[W001]: ../../../src-tauri/src/operations/update/supervisor/tests.rs "operations::update::supervisor::tests::companion_requires_exact_complete_request_and_newer_version"
[W002]: ../../../src-tauri/src/operations/update/supervisor/tests.rs "operations::update::supervisor::tests::restrict_target_hold_staged_bytes_and_only_remove_verified_completed_copy"
