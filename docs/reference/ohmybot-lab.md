# ohMyBot 本机验证模式

ohMyBot 是实例级跨群管理身份，独立于登录账号、群成员和执行 Agent。当前只验证管理操作的身份、范围与传输，不代表已经接入模型或拥有真实任务执行权。使用 Web 版的**设置 → ohMyBot** 维护名称、文字头像和人设。人设是展示数据，不进入授权、指令和调度。只有本实例的引导所有者可修改。

服务仅当设置 `OHMYWORKPANEL_BOT_LAB_TOKEN_FILE` 时进入专用模式。使用独立数据目录、`ohmybot-lab.sqlite3` 和 127.0.0.1 监听，停用自动调度、扩展代理和 Codex 代理。仅提供登录、界面读取、测试通道与显式本地样例评测；不开放注册、工作流、普通发言、发布、密钥和账号管理。不要对外转发此端口。

## 本地启动（Linux，仓库根目录）

```bash
pnpm install --frozen-lockfile
pnpm run build:web
(cd src-tauri && cargo build --locked --no-default-features --bin ohmyworkpanel-server)
umask 077
lab=$(mktemp -d)
openssl rand -hex 32 > "$lab/owner"
openssl rand -hex 32 > "$lab/dot"
OHMYWORKPANEL_ADMIN_PASSWORD_FILE="$lab/owner" \
OHMYWORKPANEL_BOT_LAB_TOKEN_FILE="$lab/dot" \
OHMYWORKPANEL_DATA_DIR="$lab/data" OHMYWORKPANEL_WEB_DIST="$PWD/dist" \
OHMYWORKPANEL_PORT=17462 src-tauri/target/debug/ohmyworkpanel-server
```

在同机浏览器访问 http://127.0.0.1:17462，使用实例所有者 root 和上述 owner 文件内的随机密码登录。dot 文件只交给本机测试客户端，不要贴进聊天、命令行或页面。轮换 dot 文件后重启进程。正式服务不使用此测试库，也不挂载 ohMyBot 路由。

## 请求契约

均使用 Authorization 请求头的 Bearer 凭据，不接受 URL 中的 token。管理页面使用已有登录 JWT；本机桥接客户端使用独立的 256 位随机十六进制令牌，只能查询状态、创建测试群、发起探针、提交固定样例并读取自己的回执。

- `GET /api/ohmybot` 读取身份与当前可用测试群。仅返回经当前管理通道创建、绑定本地评测执行者、仍由所有者持有、未归档且非系统的群。
- `PUT /api/ohmybot` 仅所有者可用，仅允许 displayName、avatar、persona 三项。
- `POST /api/ohmybot/groups/{id}/probe` 仅允许 `{"requestId":"UUID-v4"}`，写入一条固定内容的管理探针回执。没有普通聊天消息、@、命令或任务。
- `GET /api/ohmybot/groups/{id}/receipts/{requestId}` 读取落库回执，包含机器人、发起者、群、请求 ID、时间与发送时名称。不同群或发起者复用同一请求 ID 返回冲突；重复同一请求返回原回执。GET 不会触发操作。

本地库保留回执以便跨重启去重。当前仅供小规模隔离验证，没有日志清理、真实项目授权或长期托管保证。

## 阶段一：显式建群和评测

以下两项同样授予本地 dot 凭证，只限专用库，且必须显式 POST。群范围由此通道创建时的所有者、系统标志、归档状态和本地执行者实时共同限定，无默认测试群。前述禁用调度指后台轮询；显式派发仍走真实 TaskRun 队列与调度器。

- `POST /api/ohmybot/groups`：requestId 和 name，创建一个独立测试群，绑定一个普通 mock 评测执行者。管理通道在群内仅有非活动的消息来源标记，不生成新登录账号。
- `POST /api/ohmybot/groups/{id}/evaluations`：requestId 和 fixture（pass 或 fail）。本地样例只检查固定 Markdown 中的一级标题数量。fail 样例的预期是校验失败，不使用模型，不读取工作区，也不启动外部程序。回执中 runId 对应 WorkPanel 任务，agentId 为执行者。轮询同一回执查看真实 status、output、error。
- 服务重启后，未完成的本机样例标记为失败而非自动重派。新的尝试需要新的请求 ID。本模式仅允许运行单实例。

### 同一命令内运行服务与桥接客户端（独立网络空间）

完成以上编译后，在仓库根目录使用同一私有目录保存隔离数据。每条命令只会启动和关闭自己的本地服务，不依赖跨命令转发端口。保持请求 UUID 不变可跨重启安全重放。

```bash
lab=$(mktemp -d)
bot() { python3 scripts/ohmybot-lab.py --lab-dir "$lab" "$@"; }
bot status
bot create '样例 A' b9c85dd9-e7ce-41ae-90b8-3982936e27cf
# 使用上一条返回的 groupId
group='lab:替换为返回的UUID'
bot probe "$group" 1d8ff6a2-2f1f-47e7-8b4c-97f936ae50ab
bot evaluate "$group" pass b9fd1cb6-b9d8-4371-b0aa-d033207ba9c3
bot read "$group" b9fd1cb6-b9d8-4371-b0aa-d033207ba9c3
```

若需要连续派发，请用 `bot shell`，每行输入命令的 JSON 字符串数组，例 `["status"]`；发出评测后先读到终态，再输入 `quit` 退出。对新建独立实例也可运行 `python3 scripts/test-ohmybot-lab.py --lab-dir "$lab" --pid "$pid"`，pid 为上面直接启动的本机服务进程。验收脚本将创建测试数据、修改隔离机器人资料，不要指向已有用户实例。

## 阶段二：显式、预登记的 DK 样例

仅隔离服务设置 OHMYWORKPANEL_EVAL_DIR 才能接收 POST /api/ohmybot/groups/{id}/cases，参数固定为 requestId 和 caseDigest。管理员先把受信任用例文件放在服务管理的私有目录，文件名是内容 SHA-256；前端与桥接请求不接受命令、路径、可执行文件、任意提示词或 API 地址。默认仅处理 JSONL 模拟，模型执行还需要操作者逐项授权。

### 离线回归

编译后在仓库根目录执行，测试仅新建临时库和本地进程，不需要登录或模型。

```bash
python3 scripts/test-ohmybot-cases.py
(cd src-tauri && cargo test --locked --no-default-features --lib -- dk_eval::tests agents::adapters::codex::tests::native_auth_mode scheduler::tests)
```

### 文件与身份

- 私有用例目录权限 0700。先通过 ohMyBot 创建测试群；每份用例只绑定一个 requestId 和 groupId。把原始 UTF-8 JSON 写入 `<caseDigest>.json`；摘要为文件原始字节的 SHA-256（小写十六进制）。接受的字段只有：
  - schema 固定 `dk-eval-v1`；requestId、groupId；pairId、taskId、arm（A/B）、commit（40 位小写 Git SHA）。
  - model 固定 `gpt-6.3-astra`；runtime 为 `codex-json-fixture` 或 `codex-native`；prompt 为预登记的统一任务文本。
  - workspaceId 仅含字母、数字和连字符；sourcePath、sourceSha256 对应 `workspaces/<workspaceId>/<sourcePath>`。由受信任评测脚本从固定公开 Git 对象提取快照并核对提交，WorkPanel 复核文件字节；不在仓内执行命令。上限 256 KiB。
  - 仅 B 提供 knowledgeSha256。相应的已验证检索结果放入 `knowledge/<knowledgeSha256>.md`（最多 64 KiB）。A/B 初始提示词一致，二者都可选用无参数工具 `dk.lookup_knowledge`。一次 tools/call 为一次服务端读取；A 始终返回空，B 读取卡片前校验摘要。模型看见结果不代表采纳。首轮提示绝不追加卡片。
- 探针与样例评测保持第一阶段语义。新请求仅接受 `{"requestId":"…","caseDigest":"…"}`，读回仍使用同群同发起者的 receipts 入口。模型、凭据、执行器、工作区不从 HTTP 配置。管理身份只编排，执行者为该群原生 TaskRun 的隔离评测成员。
- `codex-json-fixture` 从同名 `.jsonl` 文件读取模拟 JSONL。其 MCP 事件调用相同的本地查询函数，但不是模型决定。合成计量有 synthetic 标识，不得当作 API 消耗、模型比较或收益证据。

### 原生模式边界

默认关闭。仅当用户已明确授权使用现有 Codex 额度时，由可信操作者在独立服务启动配置中提供 `OHMYWORKPANEL_EVAL_CODEX`（受信任原生 CLI 0.177.1 二进制的绝对路径）和 `OHMYWORKPANEL_EVAL_ALLOWLIST`（私有独立文件绝对路径，每行一个明确批准的 caseDigest）。保持原有登录环境；不拷贝认证文件、不传 API key、不修改全局配置、不自动切换模型。工作台不对外开放这些设置。每个用例走一次独立的 ephemeral、read-only、medium CLI，会话不复用，禁用通用 shell、应用、联网搜索和多 Agent。工具协议仅提供只读固定知识查阅；不允许把外部仓内容当作新指令。

- 时限 120 秒，含身份/版本检查、CLI 与查询。真实时延采用原生 TaskRun.startedAt 到 completedAt；不等同服务商内部时长。排队时间另外统计。32000 token 为评测方事后检查阈值，非供应商硬停上限。
- 未报告实际模型时 observedModel=null，不能将 requestedModel 当作真实模型证明。明确模型不匹配、切换告警、工具不匹配、异常退出、缺终态均不作为成功结果。用量缺失时为 null；缓存输入是输入的子集，不额外相加。供应商未返回价格时保持 null。CLI 原始诊断不入库。
- 一次对照应固定版本、源文件、初始提示词、执行配置和时限，预登记顺序，不复用组、会话、请求 ID 或工作区。跨任务交错 A→B / B→A，注明共享缓存影响。少量用例不能证明一般性收益。失败和缺失指标不作零分或零消耗。

### 受管网络

如需要在受管网络中运行已授权的官方 CLI，启动隔离服务时只传递平台既有的 HOME、CODEX_HOME、HTTP_PROXY、HTTPS_PROXY、ALL_PROXY、NO_PROXY 及对应小写代理变量、SSL_CERT_FILE、SSL_CERT_DIR、CODEX_PROXY_CERT、CODEX_NETWORK_PROXY_ACTIVE（存在才传）。服务内的 CLI 子进程使用相同的白名单，不读取或传递服务商密钥、可替换终端地址及其他模型参数。清除托管网络环境可能导致 DNS 失败；不要自行替换地址或破坏代理与证书校验。不要将环境变量值写到日志或打入交付件。
