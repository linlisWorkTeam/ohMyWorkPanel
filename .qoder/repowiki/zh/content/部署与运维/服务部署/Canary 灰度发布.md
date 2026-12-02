# Canary 灰度发布

<cite>
**本文引用的文件**   
- [scripts/deploy-canary.sh](file://scripts/deploy-canary.sh)
- [scripts/promote-canary.sh](file://scripts/promote-canary.sh)
- [scripts/lib/drain-wait.sh](file://scripts/lib/drain-wait.sh)
- [scripts/lib/prod-approval.sh](file://scripts/lib/prod-approval.sh)
- [scripts/approve-prod-release.sh](file://scripts/approve-prod-release.sh)
- [scripts/canary-announce-a2a.sh](file://scripts/canary-announce-a2a.sh)
- [scripts/freeze-prod.sh](file://scripts/freeze-prod.sh)
- [docs/release-checklist.md](file://docs/release-checklist.md)
- [src/workflow/ProjectWorkflowView.tsx](file://src/workflow/ProjectWorkflowView.tsx)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与稳定性考量](#性能与稳定性考量)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：完整发布操作手册与最佳实践](#附录完整发布操作手册与最佳实践)

## 引言
本文件面向运维、研发和发布负责人，系统化说明项目的 Canary 灰度发布流程。内容覆盖版本冻结、Canary 实例部署、健康检查、流量切换、监控观察、正式推广，以及回滚策略、灰度比例控制思路、人工审批机制和常见问题处理。文档同时解释以下脚本的职责与使用方法：
- `deploy-canary.sh`：构建并部署到 Canary 槽位，重启 Canary 服务，执行冒烟检查。
- `promote-canary.sh`：将已验证的 Canary 制品晋升到生产槽位，平滑停止并启动生产服务。
- `drain-wait.sh`：启用发布排空（Drain），等待运行中的 Agent 任务结束或超时后继续。

此外，文档还给出基于现有脚本的人工审批与回滚方案，并结合前端工作流界面展示发布状态。

## 项目结构
与 Canary 灰度发布直接相关的代码集中在 `scripts/` 目录，配合 systemd 单元文件和前端发布状态面板：
- 发布脚本：`scripts/deploy-canary.sh`、`scripts/promote-canary.sh`、`scripts/lib/drain-wait.sh`、`scripts/lib/prod-approval.sh`、`scripts/approve-prod-release.sh`、`scripts/canary-announce-a2a.sh`、`scripts/freeze-prod.sh`。
- 发布清单与验收记录：`docs/release-checklist.md`。
- 前端发布状态入口：`src/workflow/ProjectWorkflowView.tsx`。

```mermaid
graph TB
Dev["开发者"] --> DC["deploy-canary.sh<br/>构建 + 部署 Canary"]
DC --> DW["drain-wait.sh<br/>排空等待"]
DC --> CS["ohmyworkpanel-canary.service<br/>Canary 实例"]
DC --> HC["健康检查<br/>HTTP / JS / CSS / Codex :18889"]
Admin["管理员"] --> AP["approve-prod-release.sh<br/>一次性审批令牌"]
Admin --> PC["promote-canary.sh<br/>Canary → 生产"]
PC --> PS["ohmyworkpanel.service<br/>生产实例"]
PC --> PRX["ohmyworkpanel-proxy.service<br/>代理层"]
PC --> NGINX["nginx.service<br/>可选边缘入口"]
UI["ProjectWorkflowView.tsx<br/>发布状态面板"] --> DC
UI --> PC
```

**图表来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/lib/drain-wait.sh:1-63](file://scripts/lib/drain-wait.sh#L1-L63)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/canary-announce-a2a.sh:1-107](file://scripts/canary-announce-a2a.sh#L1-L107)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [src/workflow/ProjectWorkflowView.tsx:430-457](file://src/workflow/ProjectWorkflowView.tsx#L430-L457)

**章节来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/lib/drain-wait.sh:1-63](file://scripts/lib/drain-wait.sh#L1-L63)
- [docs/release-checklist.md:1-40](file://docs/release-checklist.md#L1-L40)
- [src/workflow/ProjectWorkflowView.tsx:430-457](file://src/workflow/ProjectWorkflowView.tsx#L430-L457)

## 核心组件
本节聚焦三个关键脚本及其协作方式。

### deploy-canary.sh：Canary 部署
职责要点：
- 读取发布布局变量，准备 Canary 槽位目录结构。
- 在构建前强制运行测试门禁；支持跳过构建但保留门禁。
- 构建前端与后端二进制，校验产物完整性，防止 JSX 主题标识未剥离导致白屏。
- 复制二进制、静态资源、Codex shim 脚本到 Canary 槽位，写入 `RELEASE.json`。
- 同步 Canary systemd 单元，禁用独立 Codex 代理单元，平滑重启 Canary。
- 确保生产服务未被误停，执行 HTTP、JS/CSS、Codex 健康检查。
- 输出下一步提示：A2A 公告与生产晋升所需命令。

关键行为路径：
- 构建阶段：前端使用低内存构建参数，后端使用单进程构建。
- 质量门禁：调用 `test-gate.sh`，默认不可绕过。
- 安全边界：Canary 数据目录与生产数据目录分离，不写生产 SQLite。
- 健康检查：Canary HTTP、Codex health、生产 HTTP、端口监听、前端 JS/CSS 可达性。

**章节来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)

### promote-canary.sh：Canary 晋升生产
职责要点：
- 要求 root 一次性审批令牌，否则拒绝生产变更。
- 备份上一版生产制品（仅 artifacts，不碰数据）。
- 复制 Canary 的二进制与 dist 到生产槽位，写入 `RELEASE.json`。
- 先 drain 生产 Agent 任务，再 stop→start 生产服务，避免中断式 restart 导致的半截状态。
- 恢复代理层与 nginx（如存在），执行 HTTP 与前端资源冒烟检查。
- 提供失败重试与 trap 保护，防止中途退出导致生产永久停止。

关键行为路径：
- 审批门控：通过 `lib/prod-approval.sh` 校验 `/opt/ohmyworkpanel/PROD_APPROVE`。
- 平滑升级：drain-wait → stop → start，带一次自动重试。
- 边缘服务：代理与 nginx 随环境启用。
- 数据隔离：明确不覆盖生产 SQLite 与 ohMyWorkPanel 群组数据。

**章节来源**
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

### drain-wait.sh：发布排空等待
职责要点：
- 登录目标端口，启用 `/api/ops/drain`，轮询 `running` 与 `queued`。
- 当 `running==0` 时认为可安全重启；若接口不存在则跳过等待。
- 超时后仍允许继续，但会发出警告；重启后未完成的任务会重新入队。

关键行为路径：
- 认证：使用环境变量配置的用户名密码登录。
- Drain 开关：PUT `/api/ops/drain` 开启排空。
- 轮询：GET `/api/ops/drain` 获取状态，直到 running 为 0 或超时。
- 兼容性：对旧二进制返回非 200 时跳过等待。

**章节来源**
- [scripts/lib/drain-wait.sh:1-63](file://scripts/lib/drain-wait.sh#L1-L63)

## 架构总览
下图展示从开发到生产的完整发布链路，包括门禁、Canary 部署、公告、审批、晋升与健康检查。

```mermaid
sequenceDiagram
participant Dev as "开发者"
participant Gate as "测试门禁"
participant DC as "deploy-canary.sh"
participant DW as "drain-wait.sh"
participant Can as "Canary 实例"
participant Ann as "canary-announce-a2a.sh"
participant Admin as "管理员"
participant Approve as "approve-prod-release.sh"
participant Prom as "promote-canary.sh"
participant Prod as "生产实例"
Dev->>Gate : 运行测试门禁
Gate-->>Dev : 门禁结果
Dev->>DC : 部署 Canary
DC->>DW : 排空 Canary 任务
DW-->>DC : 等待 running=0 或超时
DC->>Can : 重启 Canary 服务
DC->>Can : 健康检查 HTTP/JS/CSS/Codex
Dev->>Ann : 推送 A2A 灰度公告
Admin->>Approve : 创建一次性审批令牌
Admin->>Prom : 晋升 Canary 到生产
Prom->>DW : 排空生产任务
Prom->>Prod : stop→start 生产服务
Prom->>Prod : 代理/边缘服务检查
Prom-->>Admin : 晋升完成
```

**图表来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/lib/drain-wait.sh:1-63](file://scripts/lib/drain-wait.sh#L1-L63)
- [scripts/canary-announce-a2a.sh:1-107](file://scripts/canary-announce-a2a.sh#L1-L107)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)

## 详细组件分析

### 版本冻结与制品管理
版本冻结用于锁定生产槽位的制品快照，便于回滚与审计。项目提供两种模式：
- `from-running`：复制当前运行的二进制与 live dist。
- `from-workspace`：复制工作区构建产物。

冻结过程需要 root 一次性审批令牌，不会触碰生产 SQLite 数据，并在 `meta/RELEASE.json` 中记录 SHA256、时间戳与来源。

```mermaid
flowchart TD
Start(["开始 freeze-prod"]) --> CheckApproval["检查生产审批令牌"]
CheckApproval --> |通过| ChooseMode{"选择模式"}
ChooseMode --> |from-running| CopyRunning["复制运行中二进制与 dist"]
ChooseMode --> |from-workspace| CopyWorkspace["复制工作区构建产物"]
CopyRunning --> WriteMeta["写入 RELEASE.json"]
CopyWorkspace --> WriteMeta
WriteMeta --> End(["完成：可指向 systemd 并重启"])
```

**图表来源**
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

**章节来源**
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

### Canary 部署流程
Canary 部署是灰度的第一步，重点在于“构建门禁 + 独立数据 + 健康检查”。

```mermaid
flowchart TD
S(["进入 deploy-canary.sh"]) --> Prepare["准备 Canary 槽位目录"]
Prepare --> Gate["运行测试门禁"]
Gate --> Build{"是否构建?"}
Build --> |是| Frontend["构建前端 (低内存)"]
Frontend --> Backend["构建后端 (单进程)"]
Build --> |否| ValidateArtifacts["校验产物"]
Backend --> ValidateArtifacts
ValidateArtifacts --> CopyArtifacts["复制二进制、dist、Codex shim"]
CopyArtifacts --> WriteRelease["写入 RELEASE.json"]
WriteRelease --> SyncUnit["同步 Canary systemd 单元"]
SyncUnit --> DrainCanary["drain-wait 等待 Canary 任务结束"]
DrainCanary --> RestartCanary["重启 Canary 服务"]
RestartCanary --> HealthCheck["HTTP/JS/CSS/Codex 健康检查"]
HealthCheck --> VerifyProd["确认生产服务未被误停"]
VerifyProd --> Done(["Canary 就绪"])
```

**图表来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/lib/drain-wait.sh:1-63](file://scripts/lib/drain-wait.sh#L1-L63)

**章节来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)

### 健康检查与冒烟测试
Canary 部署完成后，脚本会自动进行多层健康检查：
- HTTP 根路径响应码。
- Codex shim 健康端点。
- 生产 HTTP 根路径响应码。
- 端口监听情况。
- 前端 JS/CSS 资源可达性，防止白屏或哈希资源缺失。

这些检查帮助快速发现构建产物不完整、前端壳崩溃、代理层异常等问题。

**章节来源**
- [scripts/deploy-canary.sh:96-108](file://scripts/deploy-canary.sh#L96-L108)
- [scripts/promote-canary.sh:106-115](file://scripts/promote-canary.sh#L106-L115)

### 流量切换与监控观察
当前仓库未实现自动化的流量比例切换控制器；流量切换通常由外部网关或代理层决定。脚本层面提供的能力包括：
- Canary 与生产双槽位并行运行，端口隔离。
- 代理层与 nginx 在晋升时按需启用与重启。
- 前端发布状态面板显示生产与 Canary 的端口与 HTTP 状态。

灰度比例建议采用外部网关按权重分流，例如：
- 初始 1%~5% 流量至 Canary。
- 观察错误率、延迟、业务指标稳定后逐步提升。
- 达到阈值后再全量切换。

```mermaid
graph TB
GW["外部网关/负载均衡器"] --> P["生产 :PROD_PORT"]
GW --> C["Canary :CANARY_PORT"]
subgraph "观察层"
Metrics["错误率/延迟/业务指标"]
Logs["日志与告警"]
UI["ProjectWorkflowView.tsx 发布状态"]
end
P --> Metrics
C --> Metrics
P --> Logs
C --> Logs
UI --> Metrics
UI --> Logs
```

[此图为概念图，不映射具体源码文件]

**章节来源**
- [src/workflow/ProjectWorkflowView.tsx:430-457](file://src/workflow/ProjectWorkflowView.tsx#L430-L457)

### 自动回滚机制
仓库未提供全自动回滚脚本，但提供了足够的安全措施与回滚路径：
- 生产制品晋升前自动备份上一版 artifacts。
- `freeze-prod.sh` 可冻结当前生产制品，便于后续重新指向 systemd 并重启。
- 文档指出运行时插件/扩展可通过运行时卸载回滚，面板本体回滚走双槽位重新 promote 上一个 canary 或生产 tar。

推荐回滚步骤：
1. 立即暂停流量切换到 Canary。
2. 使用 `freeze-prod.sh from-running` 冻结当前生产制品。
3. 如需恢复到上一个已知良好版本，重新执行 promote 或手动替换 artifacts。
4. 重启生产服务并验证。

**章节来源**
- [scripts/promote-canary.sh:21-30](file://scripts/promote-canary.sh#L21-L30)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [docs/release-runbook-2026-08-16-dsh-self-bootstrap.md:100-103](file://docs/release-runbook-2026-08-16-dsh-self-bootstrap.md#L100-L103)

### 人工审批流程
生产变更必须经过 root/admin 的一次性审批令牌：
- 使用 `approve-prod-release.sh` 创建令牌，有效期 15 分钟。
- `promote-canary.sh` 与 `freeze-prod.sh` 通过 `lib/prod-approval.sh` 校验令牌。
- 令牌首次成功后被消费删除，防止重复使用。
- 环境变量 `OHMYWORKPANEL_ALLOW_PROD_WITHOUT_APPROVAL=1` 可跳过审批，但强烈不建议在生产环境启用。

```mermaid
flowchart TD
AdminStart["管理员执行 approve-prod-release.sh"] --> CreateToken["写入 PROD_APPROVE 文件"]
CreateToken --> WaitAction["等待 promote/freeze 动作"]
WaitAction --> GateCheck{"prod-approval.sh 校验"}
GateCheck --> |通过| ActionAllowed["允许生产变更"]
GateCheck --> |失败| Block["拒绝并提示重新审批"]
ActionAllowed --> ConsumeToken["消费并删除令牌"]
```

**图表来源**
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

**章节来源**
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

### A2A 灰度公告
每次 Canary 部署成功后，应通过 `canary-announce-a2a.sh` 向“灰度测试”群推送改动点：
- 自动抓取最近 git log 作为改动摘要。
- 登录 Canary 环境，查找群管理员成员。
- 发送 A2A 消息，@管理员并要求在群内复述/确认改动清单。
- 输出消息 ID 与运行 ID，便于追踪。

**章节来源**
- [scripts/canary-announce-a2a.sh:1-107](file://scripts/canary-announce-a2a.sh#L1-L107)
- [docs/release-checklist.md:12-33](file://docs/release-checklist.md#L12-L33)

## 依赖关系分析
发布脚本之间的依赖如下：
- `deploy-canary.sh` 依赖 `release-layout.sh`、`test-gate.sh`、`lib/drain-wait.sh`。
- `promote-canary.sh` 依赖 `release-layout.sh`、`lib/prod-approval.sh`、`lib/drain-wait.sh`。
- `freeze-prod.sh` 依赖 `release-layout.sh`、`lib/prod-approval.sh`。
- `canary-announce-a2a.sh` 依赖 Canary 环境的 API（登录、群组、消息）。

```mermaid
graph LR
DC["deploy-canary.sh"] --> TL["release-layout.sh"]
DC --> TG["test-gate.sh"]
DC --> DW["lib/drain-wait.sh"]
PC["promote-canary.sh"] --> TL
PC --> PA["lib/prod-approval.sh"]
PC --> DW
FP["freeze-prod.sh"] --> TL
FP --> PA
CA["canary-announce-a2a.sh"] --> API["Canary API"]
```

**图表来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/canary-announce-a2a.sh:1-107](file://scripts/canary-announce-a2a.sh#L1-L107)

**章节来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/canary-announce-a2a.sh:1-107](file://scripts/canary-announce-a2a.sh#L1-L107)

## 性能与稳定性考量
- 构建优化：前端使用低内存构建参数，后端使用单进程构建，降低服务器压力。
- 平滑重启：通过 drain-wait 等待 Agent 任务结束，避免中断导致的数据不一致。
- 数据隔离：Canary 与生产数据目录分离，避免误写生产 SQLite。
- 健康检查：多层 HTTP、JS/CSS、Codex 健康检查，提前发现前端壳崩溃与资源缺失。
- 代理层保护：晋升时优先 stop→start，避免中断式 restart 导致的半截状态。

[本节为通用指导，不直接分析具体文件]

## 故障排查指南
常见故障与处理建议：

| 现象 | 可能原因 | 处理建议 |
|---|---|---|
| Canary 首页白屏 | 前端构建产物缺失或 JSX 主题标识未剥离 | 检查 `dist/index.html` 与 JS/CSS 可达性；确认构建未跳过必要步骤 |
| Codex 健康检查失败 | Codex shim 未启动或端口冲突 | 检查 `:18889/health` 与相关 systemd 单元 |
| 生产服务被误停 | 脚本异常或命令误用 | 立即重启生产服务；检查 `deploy-canary.sh` 是否误触生产单元 |
| 晋升被拒绝 | 缺少 root 审批令牌或令牌过期 | 执行 `approve-prod-release.sh` 重新生成令牌 |
| drain 等待超时 | Agent 任务长时间运行 | 检查任务队列；必要时延长超时或清理卡住任务 |
| 代理层不可达 | nginx 或代理服务未启动 | 检查 `ohmyworkpanel-proxy.service` 与 `nginx.service` |

**章节来源**
- [scripts/deploy-canary.sh:96-108](file://scripts/deploy-canary.sh#L96-L108)
- [scripts/promote-canary.sh:68-105](file://scripts/promote-canary.sh#L68-L105)
- [scripts/lib/drain-wait.sh:29-62](file://scripts/lib/drain-wait.sh#L29-L62)
- [scripts/lib/prod-approval.sh:16-57](file://scripts/lib/prod-approval.sh#L16-L57)

## 结论
该项目的 Canary 灰度发布流程以脚本为核心，强调门禁、数据隔离、平滑重启与人工审批。虽然未实现自动化流量比例切换，但通过双槽位并行、健康检查与代理层控制，已具备稳健的灰度基础。结合外部网关可实现渐进式流量切换，并通过冻结与备份机制支持快速回滚。建议在正式发布前严格执行检查清单，并确保 A2A 灰度公告与监控观察到位。

[本节为总结性内容，不直接分析具体文件]

## 附录：完整发布操作手册与最佳实践

### 发布前准备
- 更新文档与测试用例，确保行为变更有对应测试。
- 本地运行测试门禁，确保通过。
- 确认 Canary 与生产端口可用，代理层与 nginx 状态正常。

**章节来源**
- [docs/release-checklist.md:1-11](file://docs/release-checklist.md#L1-L11)

### 部署 Canary
1. 执行 `./scripts/deploy-canary.sh`。
2. 等待脚本完成构建、部署与健康检查。
3. 访问 Canary 地址，验证首页、登录、关键群可见性。
4. 执行 `./scripts/canary-announce-a2a.sh` 推送灰度公告。
5. 确认生产服务未被误停。

**章节来源**
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/canary-announce-a2a.sh:1-107](file://scripts/canary-announce-a2a.sh#L1-L107)
- [docs/release-checklist.md:12-33](file://docs/release-checklist.md#L12-L33)

### 灰度观察
- 观察错误率、延迟、业务指标。
- 检查日志与告警。
- 在前端发布状态面板查看生产与 Canary 的 HTTP 状态。

**章节来源**
- [src/workflow/ProjectWorkflowView.tsx:430-457](file://src/workflow/ProjectWorkflowView.tsx#L430-L457)

### 晋升生产
1. 执行 `./scripts/approve-prod-release.sh "简述原因"`。
2. 执行 `./scripts/promote-canary.sh`。
3. 等待脚本完成 drain、stop→start、代理层检查。
4. 验证生产首页、代理层与 nginx 状态。

**章节来源**
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [docs/release-checklist.md:35-40](file://docs/release-checklist.md#L35-L40)

### 回滚预案
- 暂停流量切换到 Canary。
- 使用 `./scripts/freeze-prod.sh from-running` 冻结当前生产制品。
- 如需恢复到上一个版本，重新 promote 或手动替换 artifacts。
- 重启生产服务并验证。

**章节来源**
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [docs/release-runbook-2026-08-16-dsh-self-bootstrap.md:100-103](file://docs/release-runbook-2026-08-16-dsh-self-bootstrap.md#L100-L103)

### 灰度比例控制建议
- 初始 1%~5% 流量至 Canary。
- 观察错误率、延迟、业务指标稳定后逐步提升。
- 达到阈值后再全量切换。
- 使用外部网关或负载均衡器实现比例控制。

[本节为通用指导，不直接分析具体文件]

### 最佳实践
- 始终在执行生产变更前创建一次性审批令牌。
- 每次 Canary 部署后推送 A2A 灰度公告。
- 严格区分 Canary 与生产数据目录。
- 使用 drain-wait 确保平滑重启。
- 在晋升前备份上一版生产制品。
- 在外部网关实现渐进式流量切换与快速回切。

[本节为通用指导，不直接分析具体文件]