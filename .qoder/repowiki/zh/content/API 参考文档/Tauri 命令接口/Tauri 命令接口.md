# Tauri 命令接口

<cite>
**本文引用的文件**   
- [lib.rs](file://src-tauri/src/lib.rs)
- [mod.rs](file://src-tauri/src/commands/mod.rs)
- [chat.rs](file://src-tauri/src/commands/chat.rs)
- [members.rs](file://src-tauri/src/commands/members.rs)
- [workflow.rs](file://src-tauri/src/commands/workflow.rs)
- [goals.rs](file://src-tauri/src/commands/goals.rs)
- [marketing.rs](file://src-tauri/src/commands/marketing.rs)
- [observability.rs](file://src-tauri/src/commands/observability.rs)
- [ops.rs](file://src-tauri/src/commands/ops.rs)
- [pm.rs](file://src-tauri/src/commands/pm.rs)
- [update.rs](file://src-tauri/src/commands/update.rs)
- [agents.rs](file://src-tauri/src/commands/agents.rs)
- [api.ts](file://src/api.ts)
- [types.ts](file://src/types.ts)
- [Cargo.toml](file://src-tauri/Cargo.toml)
</cite>

## 目录
1. [简介](#简介)
2. [项目结构与命令入口](#项目结构与命令入口)
3. [核心组件与调用模型](#核心组件与调用模型)
4. [架构总览](#架构总览)
5. [命令清单与详细规范](#命令清单与详细规范)
6. [依赖关系分析](#依赖关系分析)
7. [性能与异步特性](#性能与异步特性)
8. [权限控制与错误处理](#权限控制与错误处理)
9. [故障排查指南](#故障排查指南)
10. [版本兼容性与迁移指南](#版本兼容性与迁移指南)
11. [结论](#结论)

## 简介
本文件系统化梳理 ohMyWorkPanel 桌面端通过 Tauri IPC 暴露的所有命令，覆盖命令名称、参数结构、返回值类型、错误语义、权限控制、异步执行机制和异常处理策略。文档同时给出前端 `api.ts` 的调用映射、关键数据模型以及典型调用流程，帮助前端开发者在不直接操作 Rust 代码的情况下正确集成桌面能力。

## 项目结构与命令入口
Tauri 桌面应用启动时，在 GUI 模式下初始化数据库与应用状态，并通过 `tauri::generate_handler!` 注册全部 IPC 命令。命令实现按业务域拆分到 `src-tauri/src/commands` 下的多个模块，再由 `commands/mod.rs` 统一重导出。

```mermaid
graph TB
A["Tauri 应用启动<br/>src-tauri/src/lib.rs"] --> B["命令注册表<br/>generate_handler!(...)"]
B --> C["命令聚合层<br/>src-tauri/src/commands/mod.rs"]
C --> D["聊天与运行命令<br/>chat.rs"]
C --> E["成员管理命令<br/>members.rs"]
C --> F["版本与 Wave 工作流<br/>workflow.rs"]
C --> G["目标 Goal 自治循环<br/>goals.rs"]
C --> H["自我营销 Campaign<br/>marketing.rs"]
C --> I["日志与经验共享内存<br/>observability.rs"]
C --> J["运维与发布状态<br/>ops.rs"]
C --> K["项目管理 PM<br/>pm.rs"]
C --> L["自动更新<br/>update.rs"]
C --> M["Agent 检测 / OCR / 预设角色<br/>agents.rs"]
```

**图示来源**
- [lib.rs:64-191](file://src-tauri/src/lib.rs#L64-L191)
- [mod.rs:21-40](file://src-tauri/src/commands/mod.rs#L21-L40)

**章节来源**
- [lib.rs:55-191](file://src-tauri/src/lib.rs#L55-L191)
- [mod.rs:1-40](file://src-tauri/src/commands/mod.rs#L1-L40)

## 核心组件与调用模型
- 应用状态：`AppState` 持有数据库路径、取消令牌集合、调度分组集合、在线会话计数等共享资源。
- 命令签名：命令函数使用 `#[tauri::command]` 标记；需要写状态的命令通常接收 `State<'_, AppState>`，需要事件广播的命令接收 `AppHandle`。
- 返回值：命令统一返回 `AppResult<T>`，内部错误以字符串或结构化错误形式抛出，前端通过 `invoke` 的 Promise reject 捕获。
- 前端适配：`src/api.ts` 将业务方法封装为 `invoke("命令名", {参数})`，并定义 TypeScript 类型，保证前后端契约一致。

```mermaid
classDiagram
class AppState {
+db_path
+cancellations
+scheduling_groups
+live_sessions
}
class CommandLayer {
+bootstrap()
+get_group_state()
+send_message()
+cancel_run()
+retry_run()
+set_run_review()
+vote_message()
+get_message_feedback()
+get_run_phases()
+add_member()
+remove_member()
+set_admin()
+create_project_version()
+play_wave()
+release_version()
+list_goals()
+advance_goal()
+check_for_update()
+download_update()
+exit_and_install()
+detect_agent()
+ocr_image()
+ocr_image_base64()
+get_preset_roles_command()
+save_experience()
+query_experiences()
+delete_experience()
+list_logs()
+count_logs()
+clear_logs()
+ops_release_status()
+ops_job_status()
+ops_run_test_gate()
+ops_deploy_canary()
}
class FrontendApi {
+sendMessage()
+cancelRun()
+retryRun()
+setRunReview()
+voteMessage()
+getMessageFeedback()
+getRunPhases()
+addMember()
+removeMember()
+setAdmin()
+createProjectVersion()
+playWave()
+releaseVersion()
+listGoals()
+advanceGoal()
+checkForUpdate()
+downloadUpdate()
+exitAndInstall()
+detectAgent()
+ocrImage()
+ocrImageBase64()
+getPresetRoles()
+saveExperience()
+queryExperiences()
+deleteExperience()
+listLogs()
+countLogs()
+clearLogs()
+opsReleaseStatus()
+opsJob()
+opsRunTestGate()
+opsDeployCanary()
}
CommandLayer <.. FrontendApi : "invoke(\"命令名\", 参数)"
CommandLayer --> AppState : "读取/写入共享状态"
```

**图示来源**
- [lib.rs:55-61](file://src-tauri/src/lib.rs#L55-L61)
- [lib.rs:97-189](file://src-tauri/src/lib.rs#L97-L189)
- [api.ts:24-243](file://src/api.ts#L24-L243)

**章节来源**
- [lib.rs:55-61](file://src-tauri/src/lib.rs#L55-L61)
- [lib.rs:97-189](file://src-tauri/src/lib.rs#L97-L189)
- [api.ts:1-244](file://src/api.ts#L1-L244)

## 架构总览
Tauri 命令作为桌面端能力边界，承担以下职责：
- 数据访问：通过 SQLite 读写群组、成员、消息、任务、版本、目标、营销活动等数据。
- 进程与外部工具：调用系统 `curl`、`certutil` 等工具完成更新检查、下载和校验。
- 事件广播：通过 `app.emit("chat-event", ...)` 向前端推送消息、运行状态、成员变更等实时事件。
- 调度协调：将消息、版本、Wave、Goal 等动作交给调度器或插件服务执行。

```mermaid
sequenceDiagram
participant FE as "前端 api.ts"
participant IPC as "Tauri 命令层"
participant DB as "SQLite 数据库"
participant EVT as "事件总线 chat-event"
participant SCH as "调度器 scheduler"
participant PLG as "插件服务 workflow/marketing"
FE->>IPC : invoke("send_message", payload)
IPC->>DB : 插入消息、mentions、run
IPC->>EVT : emit("message_created")
IPC->>SCH : schedule_group(group_id)
IPC-->>FE : SendResult{message, runIds}
FE->>IPC : invoke("cancel_run", runId)
IPC->>DB : 更新任务状态、记录事件
IPC->>EVT : emit("run_status", "cancelled")
IPC-->>FE : void
```

**图示来源**
- [chat.rs:42-206](file://src-tauri/src/commands/chat.rs#L42-L206)
- [chat.rs:208-262](file://src-tauri/src/commands/chat.rs#L208-L262)
- [lib.rs:89-94](file://src-tauri/src/lib.rs#L89-L94)

## 命令清单与详细规范

### 群组与运行时设置
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `bootstrap` | 获取所有群组列表 | 无 | `Bootstrap.groups` | 数据库连接失败时返回错误 |
| `get_group_state` | 获取单个群组的完整状态 | `group_id` | `GroupState` | 群组不存在或查询失败时报错 |
| `get_runtime_settings` | 读取运行时配置 | 无 | `RuntimeSettings` | 默认值缺失时回退 |
| `update_runtime_settings` | 更新运行时配置 | `settings` | `RuntimeSettings` | 超出允许范围时报错 |
| `create_group` | 创建群组并可选预置 Agent 角色 | `input.name`, `input.owner_name`, `input.workspace_path`, `input.group_kind`, `input.preset_roles` | `GroupState` | 名称为空、工作区解析失败、数据库写入失败时报错 |
| `list_server_dir` | 列出服务器目录 | `path` | `DirListing` | 路径不可读时报错 |
| `create_server_dir` | 创建服务器目录 | `parent`, `name` | 新目录路径 | 创建失败时报错 |
| `update_group_workspace_cmd` | 更新群组工作区 | `group_id`, `workspace_path` | `Group` | 路径解析或数据库更新失败时报错 |
| `update_member_workspace_cmd` | 更新成员工作区 | `member_id`, `workspace_path` | `Member` | 平台锁定成员或路径解析失败时报错 |
| `get_group_announcement` | 获取群组公告 | `group_id` | `Group` | 群组不存在时报错 |
| `set_group_announcement_cmd` | 设置群组公告 | `group_id`, `announcement` | `Group` | 公告同步失败时仍可能成功保存 |
| `set_group_archived_cmd` | 归档/恢复群组 | `group_id`, `archived` | `Group` | 数据库更新失败时报错 |
| `update_member_model_cmd` | 设置成员首选模型 | `member_id`, `model` | `Member` | 平台锁定成员时报错 |

**章节来源**
- [mod.rs:82-196](file://src-tauri/src/commands/mod.rs#L82-L196)
- [mod.rs:198-299](file://src-tauri/src/commands/mod.rs#L198-L299)
- [types.ts:15-31](file://src/types.ts#L15-L31)
- [types.ts:208-218](file://src/types.ts#L208-L218)

### 聊天与运行
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `list_messages_before` | 分页加载历史消息 | `group_id`, `before_created_at`, `before_id`, `limit` | `MessagePage` | 限制范围被钳制到 `[1,200]` |
| `get_message_channel_part` | 获取消息的 thinking/artifact 内容 | `group_id`, `message_id`, `channel` | `MessageChannelPart` | 频道不存在或文本读取失败时报错 |
| `send_message` | 发送消息并触发 Agent 任务 | `group_id`, `sender_member_id`, `content`, `mention_member_ids` | `SendResult` | 消息为空、发送者无效、数据库写入失败时报错 |
| `cancel_run` | 取消运行 | `run_id` | `void` | 找不到任务时静默成功；远程连接器取消失败不影响本地状态 |
| `retry_run` | 重试运行 | `run_id` | `new_run_id` | 找不到任务时报错 |
| `set_run_review` | 人工审批/拒绝运行 | `run_id`, `decision` | `void` | decision 非 approved/rejected 或任务不在待审批状态时报错 |
| `vote_message` | 对消息点赞/点踩 | `message_id`, `member_id`, `vote` | `MessageFeedback` | 数据库投票失败时报错 |
| `get_message_feedback` | 读取消息反馈聚合 | `message_id`, `member_id` | `MessageFeedback` | 查询失败时报错 |
| `get_run_phases` | 读取运行阶段轨迹 | `run_id` | `RunPhaseEntry[]` | 查询失败时报错 |

```mermaid
sequenceDiagram
participant FE as "前端"
participant CMD as "send_message"
participant DB as "数据库"
participant EVT as "事件总线"
participant SCH as "调度器"
FE->>CMD : send_message(groupId, sender, content, mentions)
CMD->>DB : 插入消息与 mentions
CMD->>EVT : emit("message_created")
CMD->>SCH : schedule_group(groupId)
CMD-->>FE : SendResult{message, runIds}
```

**图示来源**
- [chat.rs:42-206](file://src-tauri/src/commands/chat.rs#L42-L206)

**章节来源**
- [chat.rs:7-390](file://src-tauri/src/commands/chat.rs#L7-L390)
- [types.ts:112-176](file://src/types.ts#L112-L176)

### 成员管理
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `add_member` | 添加用户、Agent、聊天机器人成员 | `input.group_id`, `input.kind`, `input.display_name`, `input.adapter`, `input.chatbot_provider`, `input.api_key`, `input.connecter_*`, `input.login_username`, `input.invite` | `AddMemberResult` | 成员类型无效、聊天机器人必填 API Key、适配器未找到、数据库写入失败时报错 |
| `list_joinable_users` | 列出可加入用户 | `group_id` | `JoinableUser[]` | 群组不存在时报错 |
| `remove_member` | 移除成员 | `group_id`, `member_id` | `void` | 平台锁定成员、移除群主、数据库更新失败时报错 |
| `set_admin` | 设置管理员 Agent | `group_id`, `member_id` | `GroupState` | 默认响应者不是活跃 Agent/聊天机器人时报错 |

**章节来源**
- [members.rs:7-298](file://src-tauri/src/commands/members.rs#L7-L298)
- [types.ts:68-102](file://src/types.ts#L68-L102)

### 版本与 Wave 工作流
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `get_version_board` | 获取版本看板 | `group_id` | `VersionBoard` | 工作流服务不可用时报错 |
| `create_project_version` | 创建项目版本 | `input.group_id`, `input.name`, `input.mode`, `input.what`, `input.who`, `input.how`, `input.oneLiner`, `input.requester_member_id` | `ProjectVersion` | 非群主/管理员时报错 |
| `update_version_roadmap` | 更新版本路线图 | `version_id`, `input` | `ProjectVersion` | 非群主/管理员时报错 |
| `start_version_ask` | 发起版本提问任务 | `version_id`, `sender_member_id` | `{version, runId}` | 非群主/管理员或 Kickoff 失败时报错 |
| `cancel_version_ask` | 取消版本提问 | `version_id`, `sender_member_id` | `ProjectVersion` | 非群主/管理员时报错 |
| `approve_version_waves` | 批准 Wave | `version_id`, `waves`, `sender_member_id` | `{version, waves}` | 非群主/管理员时报错 |
| `play_wave` | 播放 Wave | `wave_id`, `sender_member_id` | `{wave, runId}` | 非群主/管理员或 Kickoff 失败时报错 |
| `pause_wave` | 暂停 Wave | `wave_id` | `Wave` | 工作流服务报错时返回错误 |
| `advance_wave` | 推进 Wave 阶段 | `wave_id` | `Wave` | 数据库阶段推进失败时报错 |
| `play_version` | 播放版本路线图 | `version_id`, `sender_member_id` | `{wave, runId}` 或 `{status:"awaiting_release"}` | 非群主/管理员或 Kickoff 失败时报错 |
| `pause_version` | 暂停版本路线图 | `version_id` | `{ok:true}` | 数据库暂停失败时报错 |
| `release_version` | 发布版本 | `version_id`, `git_tag`, `sender_member_id` | `ProjectVersion` | 非群主/管理员或发布失败时报错 |

```mermaid
flowchart TD
Start(["开始"]) --> CheckAuth["校验发送者为群主或管理员"]
CheckAuth --> |否| Err["返回权限错误"]
CheckAuth --> |是| CreateVersion["创建工作流服务版本对象"]
CreateVersion --> Kickoff["构造管理员提示词并创建消息+run"]
Kickoff --> Schedule["调度群组执行"]
Schedule --> Return["返回版本/Wave/runId"]
```

**图示来源**
- [workflow.rs:11-223](file://src-tauri/src/commands/workflow.rs#L11-L223)
- [mod.rs:331-411](file://src-tauri/src/commands/mod.rs#L331-L411)

**章节来源**
- [workflow.rs:1-223](file://src-tauri/src/commands/workflow.rs#L1-L223)
- [types.ts:256-318](file://src/types.ts#L256-L318)

### 目标 Goal 自治循环
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `list_goals` | 列出群组目标 | `group_id` | `Goal[]` | 数据库查询失败时报错 |
| `get_goal` | 获取单个目标 | `goal_id` | `Goal?` | 查询失败或不存在时返回空 |
| `create_goal` | 创建目标 | `input.group_id`, `input.objective`, `input.budget`, `input.require_approval_each_round`, `input.auto_advance` | `Goal` | 数据库写入失败时报错 |
| `start_goal` | 启动目标 | `goal_id` | `Goal` | 状态转换失败时报错 |
| `pause_goal` | 暂停目标 | `goal_id` | `Goal` | 状态转换失败时报错 |
| `approve_goal` | 批准目标 | `goal_id` | `Goal` | 状态转换失败时报错 |
| `abort_goal` | 中止目标 | `goal_id` | `Goal` | 状态转换失败时报错 |
| `advance_goal` | 推进一步（阻塞轮询） | `goal_id` | `Goal` | 目标不存在或非 active 时报错；阻塞线程池执行 |
| `set_goal_auto_advance` | 开启/关闭自动推进 | `goal_id`, `enabled` | `Goal` | 状态更新失败时报错 |

**章节来源**
- [goals.rs:1-120](file://src-tauri/src/commands/goals.rs#L1-L120)
- [types.ts:484-542](file://src/types.ts#L484-L542)

### 自我营销 Campaign
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `create_marketing_campaign` | 创建营销活动 | `input` | `ContentCampaign` | 插件服务不可用或输入校验失败时报错 |
| `list_marketing_campaigns` | 列出营销活动 | `group_id` | `ContentCampaign[]` | 查询失败时报错 |
| `get_marketing_campaign` | 获取营销活动 | `campaign_id` | `ContentCampaign` | 不存在时报错 |
| `revise_marketing_campaign` | 修订营销活动 | `campaign_id`, `input.actorMemberId`, `input.feedback` | `ContentCampaign` | 插件服务不可用时报错 |
| `approve_marketing_campaign` | 批准营销活动 | `campaign_id`, `input.actorMemberId` | `ContentCampaign` | 状态校验失败时报错 |
| `export_marketing_campaign` | 导出营销活动 | `campaign_id` | `CampaignExport` | 导出失败时报错 |

**章节来源**
- [marketing.rs:1-76](file://src-tauri/src/commands/marketing.rs#L1-L76)

### 日志与经验共享内存
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `save_experience` | 保存经验条目 | `group_id`, `source_member_id`, `title`, `content`, `tags` | `id` | 数据库写入失败时报错 |
| `query_experiences` | 查询经验 | `group_id`, `query`, `limit` | `Experience[]` | 查询失败时报错 |
| `delete_experience` | 删除经验 | `id` | `bool` | 删除失败时报错 |
| `list_logs` | 查询日志 | `limit`, `offset`, `level`, `source`, `since` | `LogEntry[]` | 查询失败时报错 |
| `count_logs` | 统计日志数量 | `level`, `source` | `number` | 查询失败时报错 |
| `clear_logs` | 清空日志 | 无 | `void` | 清理失败时报错 |

**章节来源**
- [observability.rs:1-81](file://src-tauri/src/commands/observability.rs#L1-L81)
- [types.ts:429-470](file://src/types.ts#L429-L470)

### 运维与发布状态
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `ops_release_status` | 查询发布槽位状态 | 无 | `ReleaseStatus` | 网络或状态读取失败时返回错误 |
| `ops_job_status` | 查询运维任务快照 | 无 | `OpsJobState` | 快照构建失败时报错 |
| `ops_run_test_gate` | 触发测试门禁 | 无 | `void` | 触发失败时报错 |
| `ops_deploy_canary` | 触发灰度部署 | 无 | `void` | 触发失败时报错 |

**章节来源**
- [ops.rs:1-26](file://src-tauri/src/commands/ops.rs#L1-L26)
- [types.ts:45-66](file://src/types.ts#L45-L66)

### 项目管理 PM
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `list_roadmap_items` | 列出路线图项 | `group_id` | `RoadmapItem[]` | 查询失败时报错 |
| `create_roadmap_item` | 创建路线图项 | `input` | `RoadmapItem` | 写入失败时报错 |
| `update_roadmap_item` | 更新路线图项 | `id`, `input` | `RoadmapItem` | 更新失败时报错 |
| `delete_roadmap_item` | 删除路线图项 | `id` | `void` | 删除失败时报错 |
| `list_features` | 列出功能 | `group_id` | `Feature[]` | 查询失败时报错 |
| `create_feature` | 创建功能 | `input` | `Feature` | 写入失败时报错 |
| `update_feature` | 更新功能 | `id`, `input` | `Feature` | 更新失败时报错 |
| `delete_feature` | 删除功能 | `id` | `void` | 删除失败时报错 |
| `list_feature_tasks` | 列出功能子任务 | `feature_id` | `FeatureTask[]` | 查询失败时报错 |
| `create_feature_task` | 创建功能子任务 | `input` | `FeatureTask` | 写入失败时报错 |
| `update_feature_task` | 更新功能子任务 | `id`, `input` | `FeatureTask` | 更新失败时报错 |
| `delete_feature_task` | 删除功能子任务 | `id` | `void` | 删除失败时报错 |
| `get_roadmap_state` | 获取聚合视图 | `group_id` | `RoadmapState` | 聚合查询失败时报错 |

**章节来源**
- [pm.rs:1-103](file://src-tauri/src/commands/pm.rs#L1-L103)
- [types.ts:320-376](file://src/types.ts#L320-L376)

### 自动更新
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `check_for_update` | 检查新版本 | `manifest_url` | `UpdateCheckResult` | 清单请求失败、JSON 不合法、字段缺失时禁用更新并保留首个错误 |
| `download_update` | 下载安装包 | `url`, `expected_sha256` | `installer_path` | 下载失败、文件过小、SHA256 不匹配时报错 |
| `exit_and_install` | 退出并静默安装 | `installer_path` | `void` | 非 Windows 平台不支持；Windows 下启动安装器失败时报错 |

```mermaid
flowchart TD
Start(["开始"]) --> FetchManifest["拉取 update.json"]
FetchManifest --> ParseJson{"JSON 合法?"}
ParseJson --> |否| TryNext["尝试下一个候选源"]
ParseJson --> |是| Compare["比较当前版本与最新版本"]
Compare --> Result{"has_update?"}
Result --> |是| ReturnOk["返回 enabled=true 与下载信息"]
Result --> |否| ReturnNoUpdate["返回 has_update=false"]
TryNext --> End(["结束"])
ReturnOk --> End
ReturnNoUpdate --> End
```

**图示来源**
- [update.rs:7-119](file://src-tauri/src/commands/update.rs#L7-L119)

**章节来源**
- [update.rs:1-208](file://src-tauri/src/commands/update.rs#L1-L208)
- [types.ts:472-482](file://src/types.ts#L472-L482)

### Agent 检测、OCR 与预设角色
| 命令 | 主要用途 | 关键参数 | 返回值 | 错误处理 |
|---|---|---|---|---|
| `detect_agent` | 检测 Agent 是否就绪 | `member_id` | `"ready"` 或 `"unavailable"` | 配置文件缺失、适配器解析失败、可执行文件版本检测超时时报错 |
| `ocr_image` | 对图片进行 OCR | `image_path` | `text` | 图片读取或 OCR 失败时报错 |
| `ocr_image_base64` | 对 base64 图片进行 OCR | `base64_data` | `text` | 解码或 OCR 失败时报错 |
| `get_preset_roles_command` | 获取预设角色列表 | 无 | `PresetRole[]` | 查询失败时报错 |
| `set_member_api_key` | 设置成员 API Key | `member_id`, `api_key` | `Member` | 平台锁定成员或数据库更新失败时报错 |
| `set_member_api_url` | 设置成员 API URL | `member_id`, `api_url` | `Member` | URL 校验失败或平台锁定成员时报错 |

**章节来源**
- [agents.rs:1-121](file://src-tauri/src/commands/agents.rs#L1-L121)
- [types.ts:201-206](file://src/types.ts#L201-L206)

## 依赖关系分析
- 命令层依赖：
  - 数据库层：`open_db`、`get_group`、`group_state`、`insert_run_event`、`cancel_run`、`retry_run`、`vote_message`、`get_message_feedback`、`list_run_phases` 等。
  - 调度层：`schedule_group`、`to_scheduler`。
  - 插件服务：`require_workflow_service()`、`require_marketing_service()`。
  - 外部工具：`tokio::process::Command` 调用 `curl`、`certutil`。
  - 事件总线：`app.emit("chat-event", ChatEvent)`。
- 前端依赖：
  - `api.ts` 通过 `@tauri-apps/api/core` 的 `invoke` 调用命令。
  - `types.ts` 提供 TypeScript 类型契约，确保前后端数据结构一致。

```mermaid
graph LR
API["前端 api.ts"] --> CMD["Tauri 命令层"]
CMD --> DB["数据库层"]
CMD --> SCH["调度器"]
CMD --> PLG["插件服务"]
CMD --> EXT["外部工具 curl/certutil"]
CMD --> EVT["事件总线 chat-event"]
```

**图示来源**
- [api.ts:1-244](file://src/api.ts#L1-L244)
- [mod.rs:1-40](file://src-tauri/src/commands/mod.rs#L1-L40)
- [update.rs:27-30](file://src-tauri/src/commands/update.rs#L27-L30)

**章节来源**
- [api.ts:1-244](file://src/api.ts#L1-L244)
- [mod.rs:1-40](file://src-tauri/src/commands/mod.rs#L1-L40)
- [update.rs:27-30](file://src-tauri/src/commands/update.rs#L27-L30)

## 性能与异步特性
- 异步命令：`send_message`、`cancel_run`、`retry_run`、`set_run_review`、`vote_message`、`get_message_feedback`、`get_run_phases`、`remove_member`、`start_version_ask`、`cancel_version_ask`、`approve_version_waves`、`play_wave`、`pause_wave`、`advance_wave`、`play_version`、`pause_version`、`release_version`、`check_for_update`、`download_update`、`detect_agent`、`set_member_api_key`、`set_member_api_url` 等使用 `async` 或后台任务。
- 阻塞任务：`advance_goal` 使用 `tokio::task::spawn_blocking` 执行长时间轮询，避免阻塞事件循环。
- 并发控制：`RuntimeSettings.max_concurrent_runs`、`max_delegation_depth`、`context_message_limit`、`chat_context_message_limit` 影响调度与上下文窗口大小。
- 心跳与保活：`heartbeat_auto`、`heartbeat_focus_seconds`、`heartbeat_background_seconds` 控制 Agent 心跳频率；管理员 Agent 启用 keep-alive。

**章节来源**
- [chat.rs:42-390](file://src-tauri/src/commands/chat.rs#L42-L390)
- [goals.rs:69-109](file://src-tauri/src/commands/goals.rs#L69-L109)
- [types.ts:208-218](file://src/types.ts#L208-L218)

## 权限控制与错误处理
- 平台锁定成员：`assert_member_mutable` 阻止修改或删除平台锁定的自举 Agent（如 `bootstrap-dsh`、`linlis-super-harness`）。
- 版本管理权限：`require_desktop_version_manager` 要求发送者为群组活跃成员且为群主或管理员。
- 成员类型约束：`add_member` 校验 `kind` 为 user/agent/chatbot；chatbot 在项目群中唯一；聊天机器人必须提供 API Key。
- 错误传播：命令统一返回 `AppResult<T>`，错误以字符串或结构化错误形式抛出；前端通过 `invoke` 的 Promise reject 捕获。
- 事件一致性：多数写操作后通过 `app.emit("chat-event", ...)` 通知前端，保证 UI 与后端状态一致。

**章节来源**
- [mod.rs:65-80](file://src-tauri/src/commands/mod.rs#L65-L80)
- [mod.rs:331-353](file://src-tauri/src/commands/mod.rs#L331-L353)
- [members.rs:7-164](file://src-tauri/src/commands/members.rs#L7-L164)

## 故障排查指南
- 更新检查失败：
  - 现象：`check_for_update.enabled=false`，`error` 包含首个失败原因。
  - 排查：确认 `manifest_url` 或默认候选源可达；检查 `curl` 是否可用；查看日志中的 updater 记录。
- 下载安装包失败：
  - 现象：`download_update` 返回错误，包含 HTTP/网络错误或 SHA256 不匹配。
  - 排查：检查网络连通性、文件大小是否大于 1MB、`certutil` 是否可用。
- Agent 检测不可用：
  - 现象：`detect_agent` 返回 `"unavailable"`。
  - 排查：确认适配器 manifest 存在、可执行文件路径正确、`--version` 命令可执行。
- 消息发送失败：
  - 现象：`send_message` 抛出“消息不能为空”或“发送者不属于该群”。
  - 排查：校验 `content`、`sender_member_id`、`group_id` 有效性。
- 运行取消无效：
  - 现象：`cancel_run` 未立即停止远端任务。
  - 排查：检查 `cancellations` 表中是否存在对应 `run_id` 的取消令牌；远程连接器取消可能失败但本地状态已更新。

**章节来源**
- [update.rs:7-119](file://src-tauri/src/commands/update.rs#L7-L119)
- [update.rs:121-183](file://src-tauri/src/commands/update.rs#L121-L183)
- [agents.rs:7-65](file://src-tauri/src/commands/agents.rs#L7-L65)
- [chat.rs:42-206](file://src-tauri/src/commands/chat.rs#L42-L206)
- [chat.rs:208-262](file://src-tauri/src/commands/chat.rs#L208-L262)

## 版本兼容性与迁移指南
- Tauri 版本：项目使用 Tauri 2.8.1，命令签名与前端 `invoke` 调用方式保持向后兼容。
- 命令命名：桌面侧命令多为 snake_case，前端 `api.ts` 已封装；Web 侧路径见参考文档，重写 UI 请只调用 `api.*`。
- 双模式策略：Tauri 桌面版为主交付路径，Web 版为辅助路径；`api.ts` 与 `api-web.ts` 需保持同步。
- 迁移建议：
  - 新增命令时，先在 `lib.rs` 的 `generate_handler!` 中注册，再在 `commands/mod.rs` 中引入模块并重导出。
  - 前端新增方法时，同步更新 `api.ts` 与 `types.ts`，确保类型契约一致。
  - 涉及数据库变更时，遵循现有 `db.rs` 与迁移脚本约定，避免破坏已有数据。

**章节来源**
- [Cargo.toml:1-48](file://src-tauri/Cargo.toml#L1-L48)
- [lib.rs:97-189](file://src-tauri/src/lib.rs#L97-L189)
- [api.ts:1-244](file://src/api.ts#L1-L244)

## 结论
ohMyWorkPanel 的 Tauri 命令体系围绕群组、成员、消息、运行、版本、目标、营销、日志、运维、更新等核心领域展开，通过统一的 `AppResult` 错误模型、事件总线与调度器协作，形成稳定可扩展的桌面 IPC 接口。前端应始终通过 `api.ts` 调用命令，避免直接耦合底层命令实现，从而获得更好的跨平台兼容性与可维护性。