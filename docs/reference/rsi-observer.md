# ohMyRsiAgent 只读反馈观察

ohMyRsiAgent 是底层读取模块，不是可领取任务的 Agent 或新建工作群。它没有模型配置、执行器、调度器或写回接口，也不会根据反馈自动批准、重试或修改实现。

## 查询

`GET /api/groups/{group_id}/rsi/snapshot` 使用现有登录 JWT，要求当前用户有该群访问权限。读取数据库时使用 SQLite 只读连接；权限校验和结果查询共享一个事务快照，不初始化数据库、不恢复任务。

可选参数为 `limit`（默认 20，范围 1–50）、`beforeCreatedAt` 和 `beforeId`。翻页时后两项必须一起传入，取上一页最后一个运行的 `createdAt` 与 `id`；顺序为时间、ID 倒序。

结果包含 `runtime: "ohMyRsiAgent"`、`readOnly: true`、`groupId`、`nativeRunCount`、`unlinkedMessageCount`、`runs` 和 `hasMore`。每条运行包括原生运行 ID、请求消息 ID、Agent ID、运行状态、输出消息 ID、已有审核状态、时间、赞/踩计数及最终回复文字。

`nativeRunCount` 只统计真实 `task_runs` 数据。`unlinkedMessageCount` 包含未绑定运行的用户请求和通知消息，不能等同于任务桥数量，更不能当作运行成功次数。已有审核状态只是原样观察，不代表观察者批准了当前源码，也未自动建立源码摘要与测试证据的关联。

只返回 final 通道，不返回 thinking、工具输出或 Agent 配置。超过 1048576 个字符的原始消息不展开；最终文字最多返回 16384 个字符，省略时 `contentOmitted` 为 true。完整消息仍通过既有受授权消息接口查询。

无登录返回 401，无群访问权返回 403，不完整翻页游标返回 400。该路径没有写操作，POST/PUT/DELETE 不受支持。

## 验证范围

单元测试覆盖群隔离、失效成员、同时间翻页、通知不冒充原生任务、跨群输出引用、私有通道和配置排除、大消息省略及缺失数据库不创建。HTTP 灰度验证覆盖实际登录与无授权请求。该接口不证明 CLI 已执行、模型有自主学习能力或 CANNBench 已通过目标硬件验证。
