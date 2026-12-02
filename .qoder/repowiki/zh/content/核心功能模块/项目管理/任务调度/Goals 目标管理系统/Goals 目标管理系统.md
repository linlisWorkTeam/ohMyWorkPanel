# Goals 目标管理系统

<cite>
**本文引用的文件**   
- [openspec/changes/0001-agent-playground/specs/goals/spec.md](file://openspec/changes/0001-agent-playground/specs/goals/spec.md)
- [src-tauri/src/goals/mod.rs](file://src-tauri/src/goals/mod.rs)
- [src-tauri/src/goals/service.rs](file://src-tauri/src/goals/service.rs)
- [src-tauri/src/commands/goals.rs](file://src-tauri/src/commands/goals.rs)
- [src-tauri/src/goals/store.rs](file://src-tauri/src/goals/store.rs)
- [src-tauri/src/goals/driver.rs](file://src-tauri/src/goals/driver.rs)
- [src-tauri/src/goals/scheduler_adapter.rs](file://src-tauri/src/goals/scheduler_adapter.rs)
</cite>

## 目录
1. [引言](#引言)
2. [项目结构](#项目结构)
3. [核心组件](#核心组件)
4. [架构总览](#架构总览)
5. [详细组件分析](#详细组件分析)
6. [依赖关系分析](#依赖关系分析)
7. [性能与预算控制](#性能与预算控制)
8. [故障排查指南](#故障排查指南)
9. [结论](#结论)

## 引言
Goals 目标管理系统为群组级自治目标提供完整生命周期管理：从创建、启动、暂停、恢复、审批到终止，并通过预算护栏（轮次、时长、Token、无进展、连续失败）和人类闸门保证可控运行。系统同时支持手动“推进一步”与后台自动推进两种模式，并将状态、轮次与停止原因持久化到 SQLite，确保进程重启后可恢复。

该文档聚焦领域模型、状态机、预算控制、生命周期流程、配置示例、错误处理与关键代码路径，帮助开发者与使用者准确理解并正确使用该系统。

## 项目结构
Goals 相关实现主要位于后端 Rust 模块中，前端仅负责展示与交互；需求规范位于 OpenSpec 变更说明中。

```mermaid
graph TB
subgraph "需求与规范"
Spec["goals/spec.md"]
end
subgraph "Tauri 命令层"
CmdGoals["commands/goals.rs"]
end
subgraph "应用服务层"
Service["goals/service.rs"]
end
subgraph "领域模型与状态机"
Domain["goals/mod.rs"]
end
subgraph "执行驱动与调度适配"
Driver["goals/driver.rs"]
Scheduler["goals/scheduler_adapter.rs"]
end
subgraph "持久化"
Store["goals/store.rs"]
end
Spec --> Domain
CmdGoals --> Service
Service --> Domain
Service --> Store
CmdGoals --> Scheduler
Scheduler --> Driver
Driver --> Domain
Driver --> Store
```

**图表来源**
- [src-tauri/src/commands/goals.rs:14-119](file://src-tauri/src/commands/goals.rs#L14-L119)
- [src-tauri/src/goals/service.rs:111-201](file://src-tauri/src/goals/service.rs#L111-L201)
- [src-tauri/src/goals/mod.rs:20-161](file://src-tauri/src/goals/mod.rs#L20-L161)
- [src-tauri/src/goals/driver.rs:78-155](file://src-tauri/src/goals/driver.rs#L78-L155)
- [src-tauri/src/goals/scheduler_adapter.rs:25-227](file://src-tauri/src/goals/scheduler_adapter.rs#L25-L227)
- [src-tauri/src/goals/store.rs:81-170](file://src-tauri/src/goals/store.rs#L81-L170)

**章节来源**
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:1-382](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L1-L382)
- [src-tauri/src/commands/goals.rs:14-119](file://src-tauri/src/commands/goals.rs#L14-L119)
- [src-tauri/src/goals/service.rs:111-201](file://src-tauri/src/goals/service.rs#L111-L201)
- [src-tauri/src/goals/mod.rs:20-161](file://src-tauri/src/goals/mod.rs#L20-L161)
- [src-tauri/src/goals/driver.rs:78-155](file://src-tauri/src/goals/driver.rs#L78-L155)
- [src-tauri/src/goals/scheduler_adapter.rs:25-227](file://src-tauri/src/goals/scheduler_adapter.rs#L25-L227)
- [src-tauri/src/goals/store.rs:81-170](file://src-tauri/src/goals/store.rs#L81-L170)

## 核心组件
- 领域模型与状态机：定义 Goal、GoalBudget、GoalStatus、RoundVerdict、StopReason、GoalError、RoundOutcome 等类型，以及 start/pause/approve/abort_by_human/record_round/exhausted 等方法。
- 应用服务：封装创建、启动、暂停、批准、中止、记录轮次、查询与权限校验，并与持久化层组合。
- Tauri 命令：暴露 list/get/create/start/pause/approve/abort/advance/set_goal_auto_advance 等 IPC 接口。
- 驱动器：抽象 runner/judge，循环执行一轮直到停止或达到单次步数上限。
- 调度适配器：把一轮 goal 派发到群消息与 run，轮询完成状态，映射输出与 Token 使用。
- 持久化：SQLite 存储目标、轮次、状态、预算快照与停止原因，并提供事务更新。

**章节来源**
- [src-tauri/src/goals/mod.rs:20-161](file://src-tauri/src/goals/mod.rs#L20-L161)
- [src-tauri/src/goals/service.rs:19-201](file://src-tauri/src/goals/service.rs#L19-L201)
- [src-tauri/src/commands/goals.rs:14-119](file://src-tauri/src/commands/goals.rs#L14-L119)
- [src-tauri/src/goals/driver.rs:10-155](file://src-tauri/src/goals/driver.rs#L10-L155)
- [src-tauri/src/goals/scheduler_adapter.rs:25-227](file://src-tauri/src/goals/scheduler_adapter.rs#L25-L227)
- [src-tauri/src/goals/store.rs:81-170](file://src-tauri/src/goals/store.rs#L81-L170)

## 架构总览
Goals 系统采用分层设计：命令层接收前端请求，服务层做业务校验与状态迁移，领域模型决定状态流转与预算熔断，驱动器负责执行一轮，调度适配器对接消息与 run，持久化层落库。

```mermaid
sequenceDiagram
participant UI as "前端界面"
participant Cmd as "Tauri 命令<br/>commands/goals.rs"
participant Svc as "应用服务<br/>service.rs"
participant Dom as "领域模型<br/>mod.rs"
participant Drv as "驱动器<br/>driver.rs"
participant Sch as "调度适配器<br/>scheduler_adapter.rs"
participant DB as "持久化<br/>store.rs"
UI->>Cmd : 调用 create/start/pause/approve/abort/advance
Cmd->>Svc : 转发参数并调用服务方法
Svc->>DB : 读取/写入目标与轮次
Svc->>Dom : 执行状态迁移(record_round/start/pause/approve/abort)
note over Dom : 检查终态、预算、审批闸门
Cmd->>Sch : advance_goal 时派发一轮
Sch->>Drv : tick 执行一轮
Drv->>Dom : record_round(verdict, tokens, now)
Dom-->>Drv : RoundOutcome(Continue/AwaitApproval/Stopped)
Drv-->>Cmd : 返回最新目标快照
Cmd-->>UI : 返回结果
```

**图表来源**
- [src-tauri/src/commands/goals.rs:30-109](file://src-tauri/src/commands/goals.rs#L30-L109)
- [src-tauri/src/goals/service.rs:111-190](file://src-tauri/src/goals/service.rs#L111-L190)
- [src-tauri/src/goals/mod.rs:200-330](file://src-tauri/src/goals/mod.rs#L200-L330)
- [src-tauri/src/goals/driver.rs:95-155](file://src-tauri/src/goals/driver.rs#L95-L155)
- [src-tauri/src/goals/scheduler_adapter.rs:218-227](file://src-tauri/src/goals/scheduler_adapter.rs#L218-L227)
- [src-tauri/src/goals/store.rs:140-170](file://src-tauri/src/goals/store.rs#L140-L170)

## 详细组件分析

### 领域模型与状态机
Goal 的状态机包含 Draft、Active、Paused、AwaitingApproval、Completed、Aborted。终态 Completed 与 Aborted 不可再变更。

```mermaid
stateDiagram-v2
[*] --> Draft
Draft --> Active : "start"
Active --> Paused : "pause"
Paused --> Active : "start"
Active --> AwaitingApproval : "record_round + require_approval_each_round"
AwaitingApproval --> Active : "approve"
Active --> Completed : "record_round(GoalMet)"
Active --> Aborted : "预算耗尽/无进展/连续失败/人工中止"
Completed --> [*]
Aborted --> [*]
```

**图表来源**
- [src-tauri/src/goals/mod.rs:45-82](file://src-tauri/src/goals/mod.rs#L45-L82)
- [src-tauri/src/goals/mod.rs:200-241](file://src-tauri/src/goals/mod.rs#L200-L241)
- [src-tauri/src/goals/mod.rs:243-330](file://src-tauri/src/goals/mod.rs#L243-L330)

#### 状态转换规则
- 启动：Draft → Active，记录 started_at；Paused → Active。
- 暂停：Active → Paused。
- 审批：Active 记录一轮后若开启每轮审批，则进入 AwaitingApproval；approve 回到 Active。
- 达成：record_round(GoalMet) → Completed，立即停止。
- 中止：预算耗尽、无进展、连续失败或人工中止 → Aborted。
- 终态保护：Completed/Aborted 上任何变更返回 Terminal 错误。

**章节来源**
- [src-tauri/src/goals/mod.rs:200-241](file://src-tauri/src/goals/mod.rs#L200-L241)
- [src-tauri/src/goals/mod.rs:243-330](file://src-tauri/src/goals/mod.rs#L243-L330)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:5-18](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L5-L18)

#### 预算与护栏
GoalBudget 提供五项预算：
- max_rounds：轮次上限。
- max_wall_time_ms：墙钟时长上限。
- max_tokens：累计 Token 上限。
- max_no_progress_rounds：连续无进展阈值。
- max_consecutive_failures：连续失败阈值。

exhausted 按顺序检查这些预算，任一触达即返回对应 StopReason。

```mermaid
flowchart TD
Start(["record_round 之后"]) --> CheckRounds["检查轮次上限"]
CheckRounds --> RoundsExceeded{"超过轮次?"}
RoundsExceeded --> |是| StopRounds["停止: RoundsExhausted"]
RoundsExceeded --> |否| CheckWallTime["检查墙钟时长"]
CheckWallTime --> WallExceeded{"超过时长?"}
WallExceeded --> |是| StopWall["停止: WallTimeExhausted"]
WallExceeded --> |否| CheckTokens["检查累计 Token"]
CheckTokens --> TokensExceeded{"超过 Token?"}
TokensExceeded --> |是| StopTokens["停止: TokensExhausted"]
TokensExceeded --> |否| CheckNoProgress["检查连续无进展"]
CheckNoProgress --> NoProgressExceeded{"连续无进展达阈值?"}
NoProgressExceeded --> |是| StopNoProgress["停止: NoProgress"]
NoProgressExceeded --> |否| CheckFailures["检查连续失败"]
CheckFailures --> FailuresExceeded{"连续失败达阈值?"}
FailuresExceeded --> |是| StopFailures["停止: ConsecutiveFailures"]
FailuresExceeded --> |否| Continue["继续或等待审批"]
```

**图表来源**
- [src-tauri/src/goals/mod.rs:280-330](file://src-tauri/src/goals/mod.rs#L280-L330)

**章节来源**
- [src-tauri/src/goals/mod.rs:20-43](file://src-tauri/src/goals/mod.rs#L20-L43)
- [src-tauri/src/goals/mod.rs:280-330](file://src-tauri/src/goals/mod.rs#L280-L330)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:20-43](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L20-L43)

#### 证据账本与判定标记
- 每轮保存 summary、verdict、tokens_used、finished_at。
- 判定优先使用显式标记 `[GOAL:MET]` / `[GOAL:PROGRESS]` / `[GOAL:FAILED]`，大小写不敏感且取最后一次出现；无标记时回退关键词启发式。
- 长输出在观察阶段截断到 2000 字以内再进入证据账本。

**章节来源**
- [src-tauri/src/goals/driver.rs:157-199](file://src-tauri/src/goals/driver.rs#L157-L199)
- [src-tauri/src/goals/scheduler_adapter.rs:170-215](file://src-tauri/src/goals/scheduler_adapter.rs#L170-L215)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:71-88](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L71-L88)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:247-273](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L247-L273)

### 生命周期管理流程
- 创建：校验 groupId、objective 非空且不超过 2000 字，确保群存在，创建 Goal 并落库。
- 启动：Draft/Paused → Active，记录 started_at。
- 暂停：Active → Paused。
- 恢复：Paused → Active。
- 审批：开启每轮审批时，record_round 后进入 AwaitingApproval；approve 回到 Active。
- 终止：人工 abort → Aborted；预算或护栏触发 → Aborted；达成 → Completed。

```mermaid
sequenceDiagram
participant User as "用户"
participant Cmd as "commands/goals.rs"
participant Svc as "service.rs"
participant Dom as "mod.rs"
participant DB as "store.rs"
User->>Cmd : create_goal(input)
Cmd->>Svc : create_goal(group_id, objective, budget, approval)
Svc->>DB : create_goal(goal)
DB-->>Svc : 成功
Svc-->>Cmd : Goal(Draft)
User->>Cmd : start_goal(goal_id)
Cmd->>Svc : start_goal
Svc->>DB : update_goal(start)
DB-->>Svc : Goal(Active)
Svc-->>Cmd : Goal(Active)
User->>Cmd : pause_goal(goal_id)
Cmd->>Svc : pause_goal
Svc->>DB : update_goal(pause)
DB-->>Svc : Goal(Paused)
User->>Cmd : approve_goal(goal_id)
Cmd->>Svc : approve_goal
Svc->>DB : update_goal(approve)
DB-->>Svc : Goal(Active)
User->>Cmd : abort_goal(goal_id)
Cmd->>Svc : abort_goal
Svc->>DB : update_goal(abort)
DB-->>Svc : Goal(Aborted)
```

**图表来源**
- [src-tauri/src/commands/goals.rs:30-67](file://src-tauri/src/commands/goals.rs#L30-L67)
- [src-tauri/src/goals/service.rs:111-167](file://src-tauri/src/goals/service.rs#L111-L167)
- [src-tauri/src/goals/mod.rs:200-241](file://src-tauri/src/goals/mod.rs#L200-L241)
- [src-tauri/src/goals/store.rs:140-170](file://src-tauri/src/goals/store.rs#L140-L170)

**章节来源**
- [src-tauri/src/commands/goals.rs:30-67](file://src-tauri/src/commands/goals.rs#L30-L67)
- [src-tauri/src/goals/service.rs:111-167](file://src-tauri/src/goals/service.rs#L111-L167)
- [src-tauri/src/goals/mod.rs:200-241](file://src-tauri/src/goals/mod.rs#L200-L241)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:5-18](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L5-L18)

### 目标创建、启动、暂停、恢复、审批、终止的完整流程
- 创建：CreateGoalInput 包含 group_id、objective、budget、require_approval_each_round、auto_advance。
- 启动：start_goal 调用 service.start_goal，内部调用 domain.start。
- 暂停：pause_goal 调用 service.pause_goal，内部调用 domain.pause。
- 恢复：再次 start_goal 可从 Paused 恢复到 Active。
- 审批：require_approval_each_round=true 时，record_round 返回 AwaitApproval；approve_goal 恢复 Active。
- 终止：abort_goal 设置 Aborted 与 stop_reason；预算或护栏触发也设置为 Aborted。

**章节来源**
- [src-tauri/src/goals/mod.rs:129-161](file://src-tauri/src/goals/mod.rs#L129-L161)
- [src-tauri/src/commands/goals.rs:30-67](file://src-tauri/src/commands/goals.rs#L30-L67)
- [src-tauri/src/goals/service.rs:111-167](file://src-tauri/src/goals/service.rs#L111-L167)

### 推进一步与自动推进
- 推进一步：advance_goal 仅允许 Active 目标；选择驱动 Agent 与发送者；通过 scheduler_adapter.tick 派发一轮并轮询 run 完成；在阻塞线程池中执行。
- 自动推进：set_goal_auto_advance 可开启/关闭；后台扫描 active + auto_advance 的目标，满足冷却时间后推进；单个目标失败不影响其他目标。

```mermaid
sequenceDiagram
participant UI as "前端"
participant Cmd as "commands/goals.rs"
participant Svc as "service.rs"
participant Sch as "scheduler_adapter.rs"
participant Drv as "driver.rs"
participant DB as "store.rs"
UI->>Cmd : advance_goal(goal_id)
Cmd->>Svc : get_goal + pick_goal_actor
Cmd->>Sch : SchedulerDispatcher.new(...)
Cmd->>Sch : tick(db_path, goal_id, dispatcher, max_polls)
Sch->>Drv : GoalDriver.run(runner, judge, max_steps=1)
Drv->>Svc : record_round(verdict, tokens, now)
Svc->>DB : update_goal(record_round)
DB-->>Svc : Goal(最新快照)
Svc-->>Drv : RoundOutcome
Drv-->>Sch : StepReport
Sch-->>Cmd : TickReport
Cmd-->>UI : Goal(最新快照)
```

**图表来源**
- [src-tauri/src/commands/goals.rs:69-109](file://src-tauri/src/commands/goals.rs#L69-L109)
- [src-tauri/src/goals/scheduler_adapter.rs:218-227](file://src-tauri/src/goals/scheduler_adapter.rs#L218-L227)
- [src-tauri/src/goals/driver.rs:121-155](file://src-tauri/src/goals/driver.rs#L121-L155)
- [src-tauri/src/goals/service.rs:177-190](file://src-tauri/src/goals/service.rs#L177-L190)
- [src-tauri/src/goals/store.rs:140-170](file://src-tauri/src/goals/store.rs#L140-L170)

**章节来源**
- [src-tauri/src/commands/goals.rs:69-119](file://src-tauri/src/commands/goals.rs#L69-L119)
- [src-tauri/src/goals/scheduler_adapter.rs:218-227](file://src-tauri/src/goals/scheduler_adapter.rs#L218-L227)
- [src-tauri/src/goals/driver.rs:121-155](file://src-tauri/src/goals/driver.rs#L121-L155)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:142-190](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L142-L190)

### 权限与角色
- 写权限：平台管理员或群主可创建、启动、暂停、批准、中止目标；普通成员只能读取。
- 驱动角色：驱动者为群管理员 Agent；发送者优先群主，其次最早的活跃用户成员。
- 未设置管理员或管理员不是可用 Agent 时返回明确错误。

**章节来源**
- [src-tauri/src/goals/service.rs:19-109](file://src-tauri/src/goals/service.rs#L19-L109)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:191-220](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L191-L220)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:300-323](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L300-L323)

### 错误处理机制
- GoalError：NotActive、NotAwaitingApproval、Terminal。
- DriverError：NotActive(status)、Runner(error)、Goal(error)。
- 终端状态保护：对 Completed/Aborted 的任何变更返回 Terminal。
- 事务边界：update_goal 在同一事务内读取、修改、保存目标与轮次，失败回滚。
- 调度错误：run 不存在、发送者不属于群、prompt 为空等返回明确错误。

**章节来源**
- [src-tauri/src/goals/mod.rs:104-127](file://src-tauri/src/goals/mod.rs#L104-L127)
- [src-tauri/src/goals/driver.rs:53-76](file://src-tauri/src/goals/driver.rs#L53-L76)
- [src-tauri/src/goals/store.rs:140-170](file://src-tauri/src/goals/store.rs#L140-L170)
- [src-tauri/src/goals/scheduler_adapter.rs:53-113](file://src-tauri/src/goals/scheduler_adapter.rs#L53-L113)

## 依赖关系分析
- commands/goals.rs 依赖 service.rs 与 scheduler_adapter.rs。
- service.rs 依赖 store.rs 与 mod.rs。
- driver.rs 依赖 mod.rs。
- scheduler_adapter.rs 依赖 driver.rs、dispatch 模块与 models。
- store.rs 依赖 rusqlite 与 db 工具函数。

```mermaid
graph LR
Cmd["commands/goals.rs"] --> Svc["service.rs"]
Cmd --> Sch["scheduler_adapter.rs"]
Svc --> Dom["mod.rs"]
Svc --> St["store.rs"]
Sch --> Drv["driver.rs"]
Drv --> Dom
Sch --> Dsp["dispatch.rs"]
Sch --> Mdl["models.rs"]
St --> Db["db.rs"]
```

**图表来源**
- [src-tauri/src/commands/goals.rs:1-120](file://src-tauri/src/commands/goals.rs#L1-L120)
- [src-tauri/src/goals/service.rs:1-201](file://src-tauri/src/goals/service.rs#L1-L201)
- [src-tauri/src/goals/driver.rs:1-155](file://src-tauri/src/goals/driver.rs#L1-L155)
- [src-tauri/src/goals/scheduler_adapter.rs:1-227](file://src-tauri/src/goals/scheduler_adapter.rs#L1-L227)
- [src-tauri/src/goals/store.rs:1-170](file://src-tauri/src/goals/store.rs#L1-L170)

**章节来源**
- [src-tauri/src/commands/goals.rs:1-120](file://src-tauri/src/commands/goals.rs#L1-L120)
- [src-tauri/src/goals/service.rs:1-201](file://src-tauri/src/goals/service.rs#L1-L201)
- [src-tauri/src/goals/driver.rs:1-155](file://src-tauri/src/goals/driver.rs#L1-L155)
- [src-tauri/src/goals/scheduler_adapter.rs:1-227](file://src-tauri/src/goals/scheduler_adapter.rs#L1-L227)
- [src-tauri/src/goals/store.rs:1-170](file://src-tauri/src/goals/store.rs#L1-L170)

## 性能与预算控制
- 默认预算：max_rounds=20、max_wall_time_ms=6*60*60*1000、max_tokens=2_000_000、max_no_progress_rounds=3、max_consecutive_failures=2。
- 预算项为 0 表示不限制。
- exhausted 在每次 record_round 后评估，避免无限循环。
- 单次驱动步数上限防止无人值守时无限循环。
- 后台自动推进默认关闭，必须显式开启；两轮之间需满足冷却时间。

**章节来源**
- [src-tauri/src/goals/mod.rs:33-43](file://src-tauri/src/goals/mod.rs#L33-L43)
- [src-tauri/src/goals/mod.rs:280-330](file://src-tauri/src/goals/mod.rs#L280-L330)
- [src-tauri/src/goals/driver.rs:121-155](file://src-tauri/src/goals/driver.rs#L121-L155)
- [openspec/changes/0001-agent-playground/specs/goals/spec.md:158-190](file://openspec/changes/0001-agent-playground/specs/goals/spec.md#L158-L190)

## 故障排查指南
- 目标未处于运行中：advance_goal 前检查 status 是否为 Active。
- 目标已结束：对 Completed/Aborted 的任何变更返回 Terminal。
- 目标不在等待审批：approve_goal 前检查 status 是否为 AwaitingApproval。
- 群不存在：create_goal 前 ensure_group_exists。
- 发送者不属于该群：SchedulerDispatcher.dispatch 校验 sender_member_id。
- run 不存在：SchedulerDispatcher.poll 返回错误。
- 预算耗尽：查看 stop_reason 与 rounds 长度、started_at、total_tokens。
- 连续无进展/连续失败：检查 trailing_no_progress 与 trailing_failures。

**章节来源**
- [src-tauri/src/commands/goals.rs:77-84](file://src-tauri/src/commands/goals.rs#L77-L84)
- [src-tauri/src/goals/mod.rs:243-330](file://src-tauri/src/goals/mod.rs#L243-L330)
- [src-tauri/src/goals/service.rs:137-151](file://src-tauri/src/goals/service.rs#L137-L151)
- [src-tauri/src/goals/scheduler_adapter.rs:62-71](file://src-tauri/src/goals/scheduler_adapter.rs#L62-L71)
- [src-tauri/src/goals/scheduler_adapter.rs:115-167](file://src-tauri/src/goals/scheduler_adapter.rs#L115-L167)

## 结论
Goals 目标管理系统通过清晰的领域模型、严格的状态机与预算护栏，结合人类审批闸门与持久化保障，实现了可控、可恢复、可观测的自治目标执行。开发者可通过 Tauri 命令与服务接口进行创建、启动、暂停、恢复、审批、终止与推进一步操作；使用者可通过自动推进开关与预算配置控制目标运行行为。系统在错误处理、事务边界与角色权限方面提供了完善的保障，适合在生产环境中用于群组级任务自动化。