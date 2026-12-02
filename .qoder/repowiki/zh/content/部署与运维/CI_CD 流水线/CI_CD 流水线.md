# CI/CD 流水线

<cite>
**本文引用的文件**   
- [package.json](file://package.json)
- [.github/workflows/pr-stability.yml](file://.github/workflows/pr-stability.yml)
- [scripts/test-gate.sh](file://scripts/test-gate.sh)
- [scripts/ai-harness.test.sh](file://scripts/ai-harness.test.sh)
- [scripts/check-extension-purity.sh](file://scripts/check-extension-purity.sh)
- [scripts/deploy-canary.sh](file://scripts/deploy-canary.sh)
- [scripts/promote-canary.sh](file://scripts/promote-canary.sh)
- [scripts/approve-prod-release.sh](file://scripts/approve-prod-release.sh)
- [scripts/lib/prod-approval.sh](file://scripts/lib/prod-approval.sh)
- [scripts/freeze-prod.sh](file://scripts/freeze-prod.sh)
- [docs/testing-strategy.md](file://docs/testing-strategy.md)
- [docs/release-checklist.md](file://docs/release-checklist.md)
- [docs/how-to/run-tests.md](file://docs/how-to/run-tests.md)
- [docs/how-to/build-desktop-package.md](file://docs/how-to/build-desktop-package.md)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与资源约束](#性能与资源约束)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)
10. [附录：命令速查与环境变量](#附录命令速查与环境变量)

## 引言
本文件面向开发者与运维人员，系统化说明 ohMyWorkPanel 的持续集成、持续交付与发布流程。内容覆盖 GitHub Actions 工作流、代码质量门禁、前端与 Rust 测试执行、多环境部署策略（开发/测试/预生产/生产）、自动化测试门禁、安全与合规检查、发布审批与回滚策略，以及自定义脚本的使用与调试方法。

仓库当前已具备：
- PR 稳定性门禁：在 pull_request 到 main 以及 push 到 main/codex 分支时触发构建、测试与 Rust 检查。
- 完整项目门禁：通过 scripts/test-gate.sh 统一执行 AI 契约校验、颜色纯度检查、ESLint、前后端构建、Vitest 单测、Rust 格式化与 Clippy、扩展宿主纯度检查等。
- 灰度与生产发布脚本：deploy-canary.sh 负责灰度部署；promote-canary.sh 负责将灰度产物晋升到生产；freeze-prod.sh 用于冻结生产快照；approve-prod-release.sh 与 lib/prod-approval.sh 提供一次性根管理员审批令牌。

## 项目结构
CI/CD 相关的关键位置如下：
- .github/workflows：GitHub Actions 工作流定义。
- scripts：CI 门禁、灰度部署、生产晋升、冻结、审批等脚本。
- docs：测试策略、发版清单、如何运行测试与桌面包构建文档。
- package.json：Node 脚本入口（lint、test、build、tauri 等）。

```mermaid
graph TB
A["GitHub Actions<br/>.github/workflows/pr-stability.yml"] --> B["项目门禁<br/>scripts/test-gate.sh"]
B --> C["AI 契约校验<br/>scripts/ai-harness.test.sh"]
B --> D["颜色纯度检查<br/>pnpm run check:colors"]
B --> E["前端 Lint<br/>pnpm run lint"]
B --> F["前端构建<br/>pnpm run build / build:web"]
B --> G["前端单测<br/>vitest run"]
B --> H["Rust 格式与 Clippy<br/>cargo fmt/clippy"]
B --> I["Rust 单元测试<br/>cargo test --lib"]
B --> J["扩展宿主纯度<br/>scripts/check-extension-purity.sh"]
K["灰度部署<br/>scripts/deploy-canary.sh"] --> L["写入 canary 槽位<br/>systemd 单元"]
M["生产晋升<br/>scripts/promote-canary.sh"] --> N["写入 prod 槽位<br/>stop→start 平滑切换"]
O["冻结生产<br/>scripts/freeze-prod.sh"] --> P["只写 artifacts，不碰数据"]
Q["审批令牌<br/>scripts/approve-prod-release.sh"] --> R["lib/prod-approval.sh"]
```

图示来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

章节来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [package.json:1-39](file://package.json#L1-L39)

## 核心组件
- GitHub Actions 工作流 pr-stability.yml：
  - 触发条件：pull_request 到 main；push 到 main/codex。
  - 任务 quality：安装 Linux 构建依赖、pnpm 10、Node 22、Rust stable；pnpm install；AI 契约校验；完整项目门禁；Rust all-features check；版本与文档一致性检查。
  - 任务 windows-package：在 Windows 上构建 Tauri 安装包。
- 项目门禁 scripts/test-gate.sh：
  - 强制门禁，失败即中止；支持破窗环境变量跳过。
  - 依次执行：AI harness 测试、颜色纯度、ESLint、前端构建、Web 构建、Vitest 单测、Rust 格式化、Clippy、Rust 库测试、扩展宿主纯度检查。
- 灰度与生产脚本：
  - deploy-canary.sh：先跑门禁，再构建并安装到 canary 槽位，重启服务，健康检查与前端壳冒烟。
  - promote-canary.sh：需要 root 一次性审批；备份旧 prod artifacts；复制 canary 产物到 prod；平滑 stop→start；代理与 nginx 同步；HTTP 与静态资源健康检查。
  - freeze-prod.sh：从运行中或工作区复制 artifacts 到 prod 槽位，生成 RELEASE.json，不触碰数据库。
  - approve-prod-release.sh：创建一次性的 PROD_APPROVE 文件（有效期 15 分钟）。
  - lib/prod-approval.sh：校验 PROD_APPROVE 是否存在、是否过期、格式是否正确，并在通过后消费该令牌。

章节来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

## 架构总览
下图展示从代码提交到生产发布的端到端流程，包括 PR 门禁、灰度部署、生产晋升与冻结。

```mermaid
sequenceDiagram
participant Dev as "开发者"
participant GH as "GitHub Actions"
participant Gate as "test-gate.sh"
participant Canary as "deploy-canary.sh"
participant Prod as "promote-canary.sh"
participant Freeze as "freeze-prod.sh"
participant Approve as "approve-prod-release.sh / prod-approval.sh"
Dev->>GH : 提交 PR / push main/codex
GH->>Gate : 运行完整项目门禁
Gate-->>GH : 门禁结果成功/失败
GH-->>Dev : 门禁状态
Dev->>Canary : ./scripts/deploy-canary.sh
Canary->>Gate : 再次执行门禁
Canary-->>Dev : 灰度就绪端口/健康检查
Dev->>Approve : ./scripts/approve-prod-release.sh "原因"
Approve-->>Dev : 生成一次性审批令牌
Dev->>Prod : ./scripts/promote-canary.sh
Prod->>Approve : 校验审批令牌
Prod-->>Dev : 生产已晋升平滑 restart
Dev->>Freeze : ./scripts/freeze-prod.sh from-running|from-workspace
Freeze-->>Dev : 生产 artifacts 已冻结快照
```

图示来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

## 详细组件分析

### GitHub Actions 工作流：PR 稳定性门禁
- 触发范围：
  - pull_request 到 main。
  - push 到 main 与 codex。
- 并发控制：同一 ref 下取消进行中的任务，避免重复构建。
- quality 任务：
  - 安装 Linux 构建依赖（SQLite、GTK、WebKit、AppIndicator、SVG、Soup 等）。
  - pnpm 10 + Node 22 + Rust stable。
  - pnpm install --frozen-lockfile。
  - AI 契约校验：pnpm run check:ai（基于 scripts/ai-harness.sh）。
  - 完整项目门禁：pnpm run test:gate。
  - Rust all-features check：cargo check --all-features。
  - 版本与文档一致性：bash scripts/check-ssot.sh。
- windows-package 任务：
  - 在 windows-latest 上安装依赖并执行 pnpm tauri build。

```mermaid
flowchart TD
Start(["PR/Push 触发"]) --> Install["安装依赖<br/>pnpm + Rust + Linux 系统库"]
Install --> AI["AI 契约校验<br/>pnpm run check:ai"]
AI --> Gate["完整项目门禁<br/>pnpm run test:gate"]
Gate --> RustCheck["Rust all-features check"]
RustCheck --> SSOT["版本与文档一致性<br/>check-ssot.sh"]
SSOT --> WinBuild["Windows 打包<br/>pnpm tauri build"]
WinBuild --> End(["完成"])
```

图示来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)

章节来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)

### 项目门禁：scripts/test-gate.sh
- 目标：在 canary 部署前强制执行质量门禁，失败则阻断后续构建与部署。
- 关键步骤：
  - AI contribution harness 测试：scripts/ai-harness.test.sh。
  - 前端颜色纯度检查：pnpm run check:colors。
  - ESLint：pnpm run lint。
  - 前端构建：pnpm run build。
  - Web 构建：pnpm run build:web。
  - Vitest 单测：pnpm exec vitest run --pool=forks --maxWorkers=1。
  - Rust 格式化检查：cargo fmt --check。
  - Rust Clippy：cargo clippy --all-targets --all-features -D warnings。
  - Rust 库测试：cargo test --no-default-features --lib（子 shell ulimit 限制内存）。
  - 扩展宿主纯度检查：scripts/check-extension-purity.sh。
- 破窗机制：设置 OHMYWORKPANEL_SKIP_TEST_GATE=1 可跳过门禁（仅限紧急场景）。

```mermaid
flowchart TD
Entry(["进入 test-gate.sh"]) --> CheckSkip{"是否设置跳过标志？"}
CheckSkip --> |是| ExitOK["直接通过仅破窗"]
CheckSkip --> |否| AIHarness["AI harness 测试"]
AIHarness --> Color["颜色纯度检查"]
Color --> Lint["ESLint"]
Lint --> BuildFront["前端构建"]
BuildFront --> BuildWeb["Web 构建"]
BuildWeb --> Vitest["Vitest 单测"]
Vitest --> RustFmt["Rust 格式化检查"]
RustFmt --> Clippy["Rust Clippy"]
Clippy --> RustTest["Rust 库测试内存受限"]
RustTest --> ExtPurity["扩展宿主纯度检查"]
ExtPurity --> Done(["门禁通过"])
```

图示来源
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)

章节来源
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/ai-harness.test.sh:1-14](file://scripts/ai-harness.test.sh#L1-L14)
- [scripts/check-extension-purity.sh:1-50](file://scripts/check-extension-purity.sh#L1-L50)

### 灰度部署：scripts/deploy-canary.sh
- 功能：
  - 先执行 test-gate.sh（即使 BUILD=skip 也执行门禁）。
  - 可选构建前端与后端（低内存优化）。
  - 校验产物完整性（二进制与 dist/index.html）。
  - 防止 JSX-only theme chrome 残留导致空 #root。
  - 复制产物到 canary 槽位，写入 meta/RELEASE.json。
  - 更新 systemd 单元并重启 canary 服务。
  - 确保生产服务未被误停。
  - HTTP 健康检查与前端壳冒烟（JS/CSS 可达性）。
- 输出：canary 端口、data 目录、Codex 代理端口、下一步操作提示。

```mermaid
flowchart TD
Start(["开始 deploy-canary.sh"]) --> Gate["执行 test-gate.sh"]
Gate --> Build{"BUILD != skip ?"}
Build --> |是| Compile["构建前端与后端低内存"]
Build --> |否| SkipBuild["跳过构建"]
Compile --> Validate["校验产物完整性"]
SkipBuild --> Validate
Validate --> CopySlot["复制到 canary 槽位"]
CopySlot --> Systemd["更新 systemd 单元并重启"]
Systemd --> Health["HTTP 健康检查 + 前端壳冒烟"]
Health --> End(["灰度就绪"])
```

图示来源
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)

章节来源
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)

### 生产晋升：scripts/promote-canary.sh
- 前置条件：
  - require_prod_approval 校验一次性审批令牌（由 approve-prod-release.sh 生成）。
  - canary 槽位存在二进制与 dist。
- 行为：
  - 备份旧 prod artifacts（bin/dist/scripts/meta）。
  - 复制 canary 产物到 prod 槽位。
  - 写入 meta/RELEASE.json（包含 previousBackup）。
  - 使用 stop→start 平滑切换，并设置 EXIT/INT/TERM trap 保证中断后尝试 start。
  - 同步代理与 nginx 单元。
  - HTTP 健康检查与前端壳冒烟。
- 回滚策略：
  - 保留上一版 prod artifacts 到 release-root 下的历史目录，便于手动回滚。

```mermaid
flowchart TD
Start(["开始 promote-canary.sh"]) --> Approval["require_prod_approval 校验"]
Approval --> Artifacts{"canary 产物存在？"}
Artifacts --> |否| Error["报错退出"]
Artifacts --> |是| Backup["备份旧 prod artifacts"]
Backup --> Copy["复制 canary → prod"]
Copy --> ReleaseJson["写入 RELEASE.json"]
ReleaseJson --> Drain["drain-wait如有活跃 Agent"]
Drain --> StopStart["stop → start带 trap 保护"]
StopStart --> ProxyNginx["同步代理与 nginx"]
ProxyNginx --> Health["HTTP 健康检查 + 前端壳冒烟"]
Health --> End(["生产已晋升"])
```

图示来源
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

章节来源
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

### 冻结生产：scripts/freeze-prod.sh
- 模式：
  - from-running：从运行中二进制与 workspace dist 复制。
  - from-workspace：从工作区构建产物复制。
- 行为：
  - require_prod_approval 校验。
  - 校验源二进制与 dist/index.html。
  - 复制 artifacts 到 prod 槽位。
  - 写入 meta/RELEASE.json（source 标记为 from-running 或 from-workspace）。
  - 不触碰生产 SQLite 数据。

```mermaid
flowchart TD
Start(["开始 freeze-prod.sh"]) --> Mode{"模式选择"}
Mode --> FromRunning["from-running"]
Mode --> FromWorkspace["from-workspace"]
FromRunning --> Validate["校验源二进制与 dist"]
FromWorkspace --> Validate
Validate --> Approval["require_prod_approval 校验"]
Approval --> Copy["复制到 prod 槽位"]
Copy --> ReleaseJson["写入 RELEASE.json"]
ReleaseJson --> End(["生产 artifacts 已冻结"])
```

图示来源
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

章节来源
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

### 审批令牌：scripts/approve-prod-release.sh 与 lib/prod-approval.sh
- approve-prod-release.sh：
  - 创建一次性 PROD_APPROVE 文件，包含时间戳、用户与原因。
  - 有效期 15 分钟，首次成功后自动删除令牌。
- lib/prod-approval.sh：
  - 校验 PROD_APPROVE 是否存在、是否过期、格式是否以 approved 开头。
  - 支持 OHMYWORKPALLOW_PROD_WITHOUT_APPROVAL=1 破窗（不建议日常使用）。
  - 成功后消费令牌（删除文件），防止重用。

```mermaid
flowchart TD
Start(["调用 approve-prod-release.sh"]) --> Create["写入 PROD_APPROVE权限 600"]
Create --> End(["等待 promote/freeze 调用"])
subgraph "prod-approval.sh 校验"
CheckFile{"PROD_APPROVE 存在？"}
CheckAge{"未过期？"}
CheckFormat{"格式正确？"}
Consume["消费令牌删除文件"]
end
Start2(["promote/freeze 调用"]) --> CheckFile
CheckFile --> |否| Refuse["拒绝：缺少审批"]
CheckFile --> |是| CheckAge
CheckAge --> |否| Expired["拒绝：审批过期"]
CheckAge --> |是| CheckFormat
CheckFormat --> |否| Invalid["拒绝：格式无效"]
CheckFormat --> |是| Consume
Consume --> OK["审批通过"]
```

图示来源
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

章节来源
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

### 测试策略与覆盖率
- 测试金字塔：
  - 单测为主（Vitest + Rust #[cfg(test)]）。
  - 少量集成测试（规划中）。
  - 极少手工/冒烟（canary 登录、A2A @ 管理员、HTTPS wss 验证）。
- 当前基线：
  - 前端 Vitest：若干用例覆盖 mentions/messageContent/messageHistory/releasingState/heartbeatPolicy/extensions/memberForm/authSession/agentModels/sendKey/chatUi/markdownLite/roadmapUi/queueCounts 等。
  - Rust 单测：adapters/a2a/db/extensions/memory/metrics/scheduler/context_seams/fs_browse/orchestrator/auth/codex_proxy 等模块。
- 覆盖率要求：
  - 仓库未配置显式覆盖率阈值；门禁以“全部通过”为准。
  - 建议未来引入覆盖率报告与阈值（如 coverage report 与 threshold 检查）。
- 门禁绑定：
  - deploy-canary.sh 在构建前强制运行 test-gate.sh。
  - promote-canary.sh / freeze-prod.sh 不重复跑完整编译测试，但会做 HTTP 冒烟。

章节来源
- [docs/testing-strategy.md:1-181](file://docs/testing-strategy.md#L1-L181)
- [docs/how-to/run-tests.md:1-38](file://docs/how-to/run-tests.md#L1-L38)

### 代码质量与安全扫描
- 代码质量：
  - ESLint：pnpm run lint。
  - Rust 格式化与 Clippy：cargo fmt --check 与 cargo clippy --all-targets --all-features -D warnings。
  - 扩展宿主纯度：scripts/check-extension-purity.sh 禁止 per-extension 平台 fork。
- 安全扫描：
  - 仓库未集成第三方安全扫描工具（如 SAST/DAST/SCA）。
  - 现有安全约束体现在：
    - 生产变更需一次性 root 审批（lib/prod-approval.sh）。
    - 门禁内禁止真实 CLI 调用（尽力 smoke，不进门禁）。
    - 测试与门禁不得读写生产数据目录。
- 建议：
  - 引入 Dependabot/Renovate 管理依赖更新。
  - 引入 Trivy/GitHub Advanced Security 进行依赖漏洞与代码安全扫描。
  - 在 PR 门禁中加入许可证与敏感信息扫描。

章节来源
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/check-extension-purity.sh:1-50](file://scripts/check-extension-purity.sh#L1-L50)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)
- [docs/testing-strategy.md:1-181](file://docs/testing-strategy.md#L1-L181)

### 多环境部署策略
- 开发环境：
  - 本地 pnpm dev 启动 Vite 开发服务器。
  - 使用 src-tauri 本地调试（cargo run）。
- 测试环境（canary）：
  - 通过 deploy-canary.sh 部署到独立 data 目录与端口（默认 :18889）。
  - 每次部署后必须执行 A2A 公告（canary-announce-a2a.sh）。
- 预生产环境：
  - 当前仓库未定义独立预生产槽位；可按需新增 slot（参考 canary/prod 槽位布局）。
- 生产环境（prod）：
  - 通过 promote-canary.sh 将 canary 产物晋升到 prod 槽位。
  - 使用 stop→start 平滑切换，避免半截重启导致永久 dead。
  - 支持代理与 nginx 同步。
- 回滚策略：
  - promote-canary.sh 会备份上一版 prod artifacts（release-root 下历史目录）。
  - 若新版本异常，可手动恢复备份 artifacts 并重启服务。
  - freeze-prod.sh 可用于冻结当前生产 artifacts，便于审计与回滚。

章节来源
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [docs/release-checklist.md:1-96](file://docs/release-checklist.md#L1-L96)

### 版本标签管理与发布记录
- 当前仓库未配置 Git tag 自动化；版本信息位于 package.json 与桌面包构建文档。
- 桌面包构建：
  - 替代式发布约定：本轮验收期间统一收拢为一个版本（例如 2.1.2），同名安装包覆盖 .local-panel/release。
  - 构建脚本 scripts/build-desktop.ps1 支持一键助手（门禁 + 构建 + 覆盖发布 + 校验和）。
  - 增量编译开关：CARGO_PROFILE_RELEASE_INCREMENTAL=true。
- 发布记录：
  - 桌面端更新清单 update.json（version/notes/url/sha256）。
  - 建议在 docs/epitaph/ 下记录每次桌面发布（版本、大小、SHA-256、验证要点）。

章节来源
- [package.json:1-39](file://package.json#L1-L39)
- [docs/how-to/build-desktop-package.md:1-110](file://docs/how-to/build-desktop-package.md#L1-L110)

## 依赖关系分析
- 工作流与脚本依赖：
  - pr-stability.yml 依赖 pnpm、Node、Rust、Linux 系统库。
  - test-gate.sh 依赖 pnpm、vitest、cargo、rg（ripgrep）。
  - deploy-canary.sh 依赖 systemd、curl、ss、rg。
  - promote-canary.sh 依赖 systemd、curl、ss、rg。
  - freeze-prod.sh 依赖 cp、date、sha256sum。
  - approve-prod-release.sh 与 lib/prod-approval.sh 依赖文件系统权限与日期命令。
- 外部集成点：
  - systemd 单元（ohmyworkpanel.service、ohmyworkpanel-canary.service、ohmyworkpanel-proxy.service、nginx.service）。
  - Codex 代理（:18888/:18889）。
  - A2A 公告（canary-announce-a2a.sh）。

```mermaid
graph LR
Workflow[".github/workflows/pr-stability.yml"] --> TestGate["scripts/test-gate.sh"]
TestGate --> AIHarness["scripts/ai-harness.test.sh"]
TestGate --> ExtPurity["scripts/check-extension-purity.sh"]
Deploy["scripts/deploy-canary.sh"] --> Systemd["systemd 单元"]
Promote["scripts/promote-canary.sh"] --> Systemd
Freeze["scripts/freeze-prod.sh"] --> Systemd
Approve["scripts/approve-prod-release.sh"] --> ApprovalLib["scripts/lib/prod-approval.sh"]
```

图示来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

章节来源
- [.github/workflows/pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/approve-prod-release.sh:1-26](file://scripts/approve-prod-release.sh#L1-L26)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)

## 性能与资源约束
- 内存与并发：
  - canary 构建：CARGO_BUILD_JOBS=1、NODE_OPTIONS=--max-old-space-size=1024。
  - test-gate.sh：Vitest 使用 max-old-space-size=768；仅对 cargo 子 shell 设置 ulimit -v ≈1.8GB。
  - 禁止在门禁里拉起全量并行大型套件。
- 构建优化：
  - pnpm install --frozen-lockfile 锁定依赖。
  - Rust release 增量编译（本地桌面包构建）：CARGO_PROFILE_RELEASE_INCREMENTAL=true。
- 资源隔离：
  - canary 与 prod 使用独立 data 目录，避免互相影响。
  - 测试与门禁不得读写生产数据目录。

章节来源
- [docs/testing-strategy.md:1-181](file://docs/testing-strategy.md#L1-L181)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [docs/how-to/build-desktop-package.md:1-110](file://docs/how-to/build-desktop-package.md#L1-L110)

## 故障排查指南
- 前端白屏/壳起不来：
  - 检查 HTML 与 JS/CSS 哈希一致性（release checklist §F）。
  - 确认 HTTPS 域名下 WebSocket 为 wss://。
  - 查看 Console 是否有 React #310 错误（hooks 顺序问题）。
- promote 后服务 dead：
  - 使用 stop→start 而非 restart；promote 全程勿中断。
  - 检查 systemctl is-active 与 journal 日志。
- 单测失败：
  - 记录失败命令、完整错误与 commit。
  - 确认依赖已安装（pnpm install）与 Rust 工具链可用。
  - 若失败来自外部 CLI 未登录或未安装，标记为环境问题。
- 桌面包构建问题：
  - 使用 scripts/build-desktop.ps1 一键助手。
  - 增量编译开关：CARGO_PROFILE_RELEASE_INCREMENTAL=true。
  - 桌面日志路径：%APPDATA%\com.ohmyworkpanel.app\ohmyworkpanel.sqlite3（logs/run_events/task_runs）。

章节来源
- [docs/release-checklist.md:1-96](file://docs/release-checklist.md#L1-L96)
- [docs/how-to/run-tests.md:1-38](file://docs/how-to/run-tests.md#L1-L38)
- [docs/how-to/build-desktop-package.md:1-110](file://docs/how-to/build-desktop-package.md#L1-L110)

## 结论
本项目已建立较为完善的 CI/CD 基础能力：PR 稳定性门禁、完整项目门禁、灰度部署与生产晋升脚本、一次性 root 审批令牌、平滑服务切换与 artifacts 备份。建议未来补充：
- 覆盖率阈值与报告（前端与 Rust）。
- 安全扫描（SAST/DAST/SCA）与依赖漏洞管理。
- Git tag 自动化与发布清单（CHANGELOG/Release Notes）。
- 预生产环境槽位与自动化冒烟。
- 可观测性与告警（Prometheus/Grafana/日志聚合）。

## 附录：命令速查与环境变量
- 常用命令：
  - pnpm test：运行前端单测。
  - cd src-tauri && cargo test --no-default-features --lib：运行 Rust 单测。
  - pnpm run test:gate：执行完整项目门禁。
  - ./scripts/deploy-canary.sh：部署 canary。
  - ./scripts/approve-prod-release.sh "原因"：创建一次性审批令牌。
  - ./scripts/promote-canary.sh：晋升 canary 到生产。
  - ./scripts/freeze-prod.sh from-running|from-workspace：冻结生产 artifacts。
- 关键环境变量：
  - OHMYWORKPANEL_SKIP_TEST_GATE=1：跳过门禁（仅破窗）。
  - OHMYWORKPALLOW_PROD_WITHOUT_APPROVAL=1：跳过生产审批（不建议）。
  - CARGO_BUILD_JOBS=1：限制 Rust 构建并发。
  - NODE_OPTIONS=--max-old-space-size=...：控制 Node 堆大小。
  - OHMYWORKPANEL_DRAIN_TIMEOUT=...：drain-wait 超时（秒）。
  - PROD_APPROVAL_FILE：审批令牌文件路径（默认 /opt/ohmyworkpanel/PROD_APPROVE）。
  - PROD_APPROVAL_MAX_AGE_SEC：审批令牌有效期（默认 900 秒）。

章节来源
- [docs/how-to/run-tests.md:1-38](file://docs/how-to/run-tests.md#L1-L38)
- [scripts/test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [scripts/deploy-canary.sh:1-114](file://scripts/deploy-canary.sh#L1-L114)
- [scripts/promote-canary.sh:1-119](file://scripts/promote-canary.sh#L1-L119)
- [scripts/freeze-prod.sh:1-68](file://scripts/freeze-prod.sh#L1-L68)
- [scripts/lib/prod-approval.sh:1-58](file://scripts/lib/prod-approval.sh#L1-L58)