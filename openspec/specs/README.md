# Capability 清单

行为契约按 capability 组织。状态说明：

- **seeded**：已有 spec，可直接作为契约依据
- **partial**：部分行为已迁入，缺口在文件内标注
- **todo**：行为仍散落在旧文档/代码，等待迁移

| Capability | 覆盖范围 | 代码入口 | 状态 |
|---|---|---|---|
| [pages-workbench](pages-workbench/spec.md) | 官网示例派工、验收、交付与回放 | `site/prototype/` | seeded |
| [kernel](kernel/spec.md) | 服务注册表、依赖声明、可撤销副作用 | `src-tauri/src/kernel/` | seeded（v0） |
| goals | 群组级目标、预算护栏、人类闸门 | `src-tauri/src/goals/` | partial（delta 见 `changes/0001-agent-playground/specs/goals/`） || [extensions](extensions/spec.md) | 扩展发现、清单契约、同源反代、页签可见性 | `src-tauri/src/extensions.rs`、`src/extensions/` | seeded |
| accounts | 注册、登录、邀请、会话、在线状态 | `src-tauri/src/accounts/`、`src/accounts/` | todo |
| groups | 建群、工作区绑定、群公告、群类型 | `src-tauri/src/groups/`、`src/groups/` | todo |
| members | 成员增删、模型与 API 配置、队列可见性 | `src-tauri/src/members/`、`src/members/` | todo |
| messages | 消息发送、提及、流式增量、历史窗口 | `src-tauri/src/db.rs`、`src/chat/` | todo |
| runs | 任务调度、串行约束、取消/重试、重启恢复 | `src-tauri/src/scheduler.rs` | todo |
| [workflow](workflow/spec.md) | 版本、Roadmap、Ask、Wave、发布标记、版本板 | `src-tauri/src/workflow.rs`、`src/workflow/` | seeded |
| [marketing](marketing/spec.md) | 已停用，保留旧数据 | `src-tauri/src/marketing/`、`src/marketing/` | retired |
| operations | 日志、指标、发布 drain、保活 | `src-tauri/src/operations/`、`src/observability/` | todo |
| agent-runtime | CLI 适配器、模型目录、Connecter 远程 provider | `src-tauri/src/agents/` | todo |

迁移顺序：先迁移正在被改动的 capability，不做一次性重写。新增 capability 必须直接以 spec 形式落地。
