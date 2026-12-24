# Contributing

感谢参与 ohMyWorkPanel。请保持改动小而清晰，并优先补充与行为变化对应的文档。

## 本地开发环境

要求：

- Node.js 22.23.5
- pnpm 10.34.9
- Rust 1.100.1（仅桌面模式、Rust 后端或 Rust 测试需要）
- Windows 桌面开发需要 WebView2

安装依赖并启动浏览器开发模式：

```bash
pnpm install
pnpm dev
```

常用检查命令：

```bash
pnpm test
pnpm run test:gate
cd src-tauri
cargo test --no-default-features --lib
```

真实 Agent CLI 的 smoke 检查是尽力项，不应把未安装或未登录的 CLI 当作代码测试失败。

## 代码放置规则

目录是架构文档。新增代码按产品领域放入 `src/accounts/`、`src/chat/`、`src/groups/`、`src/members/`、`src/agents/`、`src/workflow/`、`src/extensions/`、`src/observability/` 或对应 Rust 领域目录，不把业务文件重新平铺到入口目录，也不创建 `misc`、`helpers`、`common` 等无明确边界的收容目录。

完整规则和当前目录图见 [`docs/reference/code-organization.md`](docs/reference/code-organization.md)。目录迁移必须保持 Tauri IPC、Web API 和 SQLite schema 兼容；行为变更应另行提交。

## AI Agent 贡献

AI 编码和提交必须遵循 [`docs/reference/ai-contribution-harness.md`](docs/reference/ai-contribution-harness.md)。编码过程中运行 `pnpm run check:ai`；commit subject 先用 `./scripts/ai-harness.sh commit-message "type: summary"` 验证；提交后、创建 PR 前在干净工作树运行 `pnpm run submit:ai`。

Harness 只验证可自动执行的底线，不替代设计评审、canary 验证或生产批准，也不会替 AI 创建 commit、push 或 promote。

## 提交 Pull Request

1. 从最新默认分支创建分支，并只提交与问题相关的文件。
2. 修改行为时同步更新对应文档；文档只使用 Markdown，不引入额外文档构建工具。
3. 在本地运行与改动相关的测试，并在 PR 描述中记录命令和结果。
4. 提交 PR，说明背景、改动、验证方式和已知限制。
5. 根据评审意见修改后再合并；不要把密钥、登录态、数据库或构建产物提交到仓库。

## 提交信息建议

建议使用简短的类型前缀：

```text
docs: reorganize user documentation
fix: handle empty group state
feat: add adapter setting
test: cover message parsing
chore: update dependencies
```

从 `main` 创建分支。纯文档提交也须先通过 `pnpm run test:gate`，并注明无行为变更。提交后检查 [PR 工作流](.github/workflows/pr-stability.yml)。
