# GitHub Actions 工作流

<cite>
**本文引用的文件**   
- [pr-stability.yml](file://.github/workflows/pr-stability.yml)
- [ci.yml.disabled](file://.github/workflows/ci.yml.disabled)
- [package.json](file://package.json)
- [test-gate.sh](file://scripts/test-gate.sh)
- [ai-harness.sh](file://scripts/ai-harness.sh)
</cite>

## 目录
1. [简介](#简介)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与缓存策略](#性能与缓存策略)
8. [自定义与扩展指南](#自定义与扩展指南)
9. [故障排查指南](#故障排查指南)
10. [结论](#结论)

## 简介
本仓库的持续集成由 GitHub Actions 驱动，当前启用的是 PR 稳定性门禁工作流。该工作流在拉取请求和推送至受保护分支时触发，执行前端代码质量检查、完整测试门控、Rust 编译检查、版本与文档一致性校验，并在 Windows 上构建 Tauri 安装包。同时，仓库内还保留了一个已禁用的 CI 工作流，可作为历史参考或二次启用的基线。

## 项目结构
GitHub Actions 相关配置集中在 `.github/workflows` 目录：
- `pr-stability.yml`：当前启用的 PR 稳定性门禁工作流。
- `ci.yml.disabled`：历史 CI 工作流（已禁用），用于对比不同阶段的质量门控策略。

脚本层提供可复用的质量门控与 AI 贡献约束：
- `scripts/test-gate.sh`：统一的前端与 Rust 质量门控入口。
- `scripts/ai-harness.sh`：AI 贡献的结构化检查脚本，包含提交信息规范、源码结构约束、Markdown 链接校验等。

```mermaid
graph TB
A["GitHub 事件<br/>pull_request / push"] --> B[".github/workflows/pr-stability.yml"]
B --> C["quality 任务<br/>Ubuntu 环境"]
B --> D["windows-package 任务<br/>Windows 环境"]
C --> E["pnpm install --frozen-lockfile"]
C --> F["scripts/ai-harness.sh check"]
C --> G["scripts/test-gate.sh"]
C --> H["cargo check --all-features"]
C --> I["scripts/check-ssot.sh"]
D --> J["pnpm tauri build"]
```

**图表来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

**章节来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [ci.yml.disabled:1-45](file://.github/workflows/ci.yml.disabled#L1-L45)

## 核心组件
- PR 稳定性门禁工作流：负责在 PR 与特定分支推送时执行稳定性质检。
- 质量门控脚本：封装前端 lint、构建、测试与 Rust 格式、Clippy、单元测试等步骤。
- AI 贡献约束脚本：确保仓库结构、提交信息与文档链接符合约定。
- Windows Tauri 打包任务：在 Windows 环境构建桌面安装包。

**章节来源**
- [pr-stability.yml:16-91](file://.github/workflows/pr-stability.yml#L16-L91)
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

## 架构总览
PR 稳定性门禁工作流将质量检查拆分为两个并行度较低但职责清晰的阶段：
- quality：Linux 环境下的前端与 Rust 全量检查。
- windows-package：依赖 quality 成功后，在 Windows 环境构建 Tauri 安装包。

```mermaid
sequenceDiagram
participant GH as "GitHub"
participant WF as "PR 稳定性工作流"
participant Q as "quality 任务"
participant W as "windows-package 任务"
participant TG as "test-gate.sh"
participant AH as "ai-harness.sh"
GH->>WF : 触发 pull_request / push
WF->>Q : 启动 Linux 检查
Q->>AH : 运行 AI 贡献检查
Q->>TG : 运行完整质量门控
Q->>Q : cargo check --all-features
Q->>Q : scripts/check-ssot.sh
alt quality 成功
WF->>W : 启动 Windows 打包
W->>W : pnpm tauri build
else quality 失败
WF-->>GH : 标记失败
end
```

**图表来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

## 详细组件分析

### PR 稳定性门禁工作流
- 触发条件
  - 对 main 分支的 pull_request。
  - 向 main 与 codex 分支的 push。
- 权限与并发
  - 仅授予读取仓库内容的权限。
  - 使用基于 workflow 与 ref 的并发组，取消进行中的重复任务。
- quality 任务
  - 安装 Linux 构建依赖（SQLite、WebKitGTK、GTK、AppIndicator、SVG、Soup）。
  - 使用 pnpm v10 与 Node.js 22，并启用 pnpm 缓存。
  - 安装 Rust stable 工具链。
  - 冻结依赖安装。
  - 运行 AI 贡献检查与环境变量 `AI_HARNESS_BASE_REF`。
  - 运行完整质量门控脚本。
  - 执行 Rust 全特性编译检查。
  - 执行版本与文档一致性检查。
- windows-package 任务
  - 依赖 quality 成功。
  - 在 Windows 环境安装依赖并构建 Tauri 安装包。

```mermaid
flowchart TD
Start(["工作流开始"]) --> Trigger{"触发条件匹配？"}
Trigger --> |是| Quality["quality 任务"]
Trigger --> |否| End(["结束"])
Quality --> InstallDeps["安装系统依赖与工具链"]
InstallDeps --> PnpmInstall["pnpm install --frozen-lockfile"]
PnpmInstall --> AIHarness["AI 贡献检查"]
AIHarness --> TestGate["完整质量门控"]
TestGate --> RustCheck["cargo check --all-features"]
RustCheck --> SSOT["版本与文档一致性检查"]
SSOT --> WinPackage{"是否继续 Windows 打包？"}
WinPackage --> |是| BuildWin["pnpm tauri build"]
WinPackage --> |否| End
BuildWin --> End(["结束"])
```

**图表来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)

**章节来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)

### 完整质量门控脚本 test-gate.sh
- 设计目标
  - 作为 canary 发布前的强制质量门，默认失败关闭。
  - 支持通过环境变量跳过（仅限紧急场景）。
- 关键步骤
  - 设置并发构建参数与 Node 堆大小限制。
  - 运行 AI 贡献测试辅助脚本。
  - 前端颜色纯度检查。
  - ESLint 代码风格检查。
  - 生产构建与 Web 构建。
  - Vitest 单元测试（单 worker，避免内存压力）。
  - Rust 格式化检查与 Clippy 严格模式。
  - Rust 库级单元测试（无 GUI 特性）。
  - 扩展宿主纯净性检查。
- 环境变量
  - `OHMYWORKPANEL_SKIP_TEST_GATE=1`：跳过门控（break-glass）。
  - `CARGO_BUILD_JOBS`：控制 Rust 构建并发。
  - `NODE_OPTIONS`：限制 Node 堆大小，保障测试稳定性。

```mermaid
flowchart TD
Entry(["test-gate.sh 入口"]) --> SkipCheck{"是否跳过门控？"}
SkipCheck --> |是| ExitSkip["输出警告并退出"]
SkipCheck --> |否| EnvSetup["设置构建与内存参数"]
EnvSetup --> AIHarnessTest["AI 贡献测试辅助"]
AIHarnessTest --> ColorCheck["前端颜色纯度检查"]
ColorCheck --> Lint["ESLint 检查"]
Lint --> Build["前端生产构建"]
Build --> BuildWeb["Web 生产构建"]
BuildWeb --> UnitTests["Vitest 单元测试"]
UnitTests --> RustFmt["Rust 格式化检查"]
RustFmt --> Clippy["Rust Clippy 严格检查"]
Clippy --> RustLibTest["Rust 库单元测试"]
RustLibTest --> ExtPurity["扩展宿主纯净性检查"]
ExtPurity --> Success["门控通过"]
```

**图表来源**
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)

**章节来源**
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)

### AI 贡献约束脚本 ai-harness.sh
- 功能范围
  - 提交信息规范化校验（Conventional Commits 前缀、长度、标点）。
  - 源码结构约束（禁止 src 顶层散落业务文件；Rust 新模块需进入领域目录）。
  - 追踪卫生检查（禁止备份文件、禁止未关联 issue/spec/docs 的 TODO/FIXME）。
  - Markdown 链接有效性检查（本地相对路径）。
  - Shell 语法检查与 Node 脚本静态检查。
- 模式
  - check：快速结构、文档与脚本检查。
  - commit-message：校验指定提交主题。
  - submit：校验 HEAD 与干净工作区，再运行完整质量门控。
- 环境变量
  - `AI_HARNESS_BASE_REF`：用于比较基准分支，优先使用 PR base_ref，其次 origin/main，最后 HEAD^。

```mermaid
flowchart TD
Mode["选择模式"] --> Check{"check 模式？"}
Check --> |是| FastChecks["快速检查：结构/卫生/链接/脚本"]
Check --> |否| CommitMsg{"commit-message 模式？"}
CommitMsg --> |是| ValidateSubject["校验提交主题"]
CommitMsg --> |否| Submit{"submit 模式？"}
Submit --> CleanWorktree["校验干净工作区"]
CleanWorktree --> RunGate["运行 test:gate"]
FastChecks --> Done["完成"]
ValidateSubject --> Done
RunGate --> Done
```

**图表来源**
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

**章节来源**
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

### 历史 CI 工作流 ci.yml.disabled
- 作用
  - 展示早期 CI 流程：push 到 master 与所有 pull_request。
  - 执行前端单元测试、Rust 库测试、扩展宿主纯净性检查与版本/文档一致性检查。
- 差异点
  - 使用 Node.js 20 与 pnpm v11。
  - 直接调用 vitest 与 cargo test，而非统一的 test-gate.sh。
  - 未包含 Windows 打包任务。

**章节来源**
- [ci.yml.disabled:1-45](file://.github/workflows/ci.yml.disabled#L1-L45)

## 依赖关系分析
- 工作流与脚本依赖
  - pr-stability.yml 依赖 pnpm、Node.js、Rust 工具链与系统依赖。
  - quality 任务依赖 ai-harness.sh 与 test-gate.sh。
  - windows-package 任务依赖 pnpm 与 Tauri CLI。
- 脚本内部依赖
  - test-gate.sh 依赖前端构建工具链、Rust 工具链与脚本 check-extension-purity.sh。
  - ai-harness.sh 依赖 git、Python（可选，用于 Markdown 链接检查）与 Node.js。

```mermaid
graph LR
PRWorkflow[".github/workflows/pr-stability.yml"] --> AITools["scripts/ai-harness.sh"]
PRWorkflow --> Gate["scripts/test-gate.sh"]
Gate --> Frontend["pnpm + Vite + ESLint + Vitest"]
Gate --> Rust["cargo fmt/clippy/test"]
PRWorkflow --> WindowsBuild["Windows Tauri 构建"]
```

**图表来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

**章节来源**
- [pr-stability.yml:1-91](file://.github/workflows/pr-stability.yml#L1-L91)
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [ai-harness.sh:1-146](file://scripts/ai-harness.sh#L1-L146)

## 性能与缓存策略
- 依赖缓存
  - 使用 actions/setup-node@v4 的 pnpm 缓存，加速依赖安装。
  - 冻结依赖安装（--frozen-lockfile）保证构建确定性。
- 构建优化
  - 前端单元测试使用单 worker（--maxWorkers=1）降低内存峰值。
  - Rust 构建并发可通过 CARGO_BUILD_JOBS 控制。
  - Node 堆大小通过 NODE_OPTIONS 限制，避免 Wasm 测试内存不足。
- 并发控制
  - 工作流级别 concurrency 组避免重复运行相同 ref 的任务。

**章节来源**
- [pr-stability.yml:12-14](file://.github/workflows/pr-stability.yml#L12-L14)
- [pr-stability.yml:39-51](file://.github/workflows/pr-stability.yml#L39-L51)
- [test-gate.sh:14-16](file://scripts/test-gate.sh#L14-L16)
- [test-gate.sh:33-34](file://scripts/test-gate.sh#L33-L34)

## 自定义与扩展指南
- 新增检查步骤
  - 在 quality 任务中添加新的 step，例如新增静态分析或安全扫描。
  - 将通用逻辑抽取为 scripts 下的可复用脚本，并在 test-gate.sh 中调用。
- 调整触发条件
  - 修改 on.pul l_request 与 on.push 的 branches 列表以适配新的分支策略。
- 扩展多平台构建
  - 复制 windows-package 任务模板，新增 macOS 或 Linux 包构建任务。
- 环境变量扩展
  - 在工作流 steps 中注入新的环境变量，供脚本使用（如 feature flags）。
- 启用历史 CI
  - 若需要恢复旧版 CI，可将 ci.yml.disabled 重命名为 ci.yml，并根据当前工具链调整 Node.js 与 pnpm 版本。

**章节来源**
- [pr-stability.yml:3-14](file://.github/workflows/pr-stability.yml#L3-L14)
- [pr-stability.yml:16-91](file://.github/workflows/pr-stability.yml#L16-L91)
- [ci.yml.disabled:1-45](file://.github/workflows/ci.yml.disabled#L1-L45)

## 故障排查指南
- 常见失败原因
  - 前端构建失败：检查 vite 配置与依赖完整性，确认 pnpm 缓存有效。
  - 单元测试失败：关注内存限制与 worker 数量，必要时调整 NODE_OPTIONS 或 maxWorkers。
  - Rust 编译失败：确认系统依赖安装正确，Cargo 工具链版本稳定。
  - AI 贡献检查失败：修正 src 顶层业务文件位置，清理 TODO/FIXME 或未关联 issue 的注释。
  - Markdown 链接失效：修复 docs 与 README 中的相对链接。
- 调试建议
  - 在本地运行 pnpm run test:gate 与 pnpm run check:ai 复现问题。
  - 查看 GitHub Actions 日志中的具体 step 输出，定位失败步骤。
  - 临时使用 OHMYWORKPANEL_SKIP_TEST_GATE=1 绕过门控（仅限紧急场景）。
- 回滚与恢复
  - 若 CI 被误改，可恢复 pr-stability.yml 与相关脚本。
  - 如需临时启用历史 CI，可重命名 ci.yml.disabled 并调整工具链版本。

**章节来源**
- [test-gate.sh:1-55](file://scripts/test-gate.sh#L1-L55)
- [ai-harness.sh:24-117](file://scripts/ai-harness.sh#L24-L117)
- [pr-stability.yml:26-65](file://.github/workflows/pr-stability.yml#L26-L65)

## 结论
当前 PR 稳定性门禁工作流通过分层检查与跨平台构建，确保代码质量与发布稳定性。结合可复用的质量门控脚本与 AI 贡献约束，团队可在保持开发效率的同时，维持严格的工程规范。未来可根据业务需求扩展多平台构建、引入更多静态分析与安全扫描，并持续优化工具链与缓存策略以提升流水线性能。