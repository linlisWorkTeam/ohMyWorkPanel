# RSI delivery

## ADDED Requirements

### Requirement: 内置自举群工作台可见性

Web 和桌面工作台 MUST 仅从日常入口隐藏稳定 ID 为 `seed-group-ohmyworkpanel` 的 RSI 群。该群的授权直接读取 MUST 带有可验证的 RSI 标识，并保留其既有数据和权限。

#### Scenario: 只有内置群

- **GIVEN** 用户可访问的群只有 RSI 群
- **WHEN** 首次打开工作台或重连恢复
- **THEN** 显示现有工作台空状态
- **AND** 活跃和归档列表均无 RSI 群

#### Scenario: 同名业务群和共享工作区

- **GIVEN** 同一账号可访问 RSI 群和同名业务群，两群共享工作区
- **WHEN** 用户进入工作台并打开交付视图
- **THEN** 业务群正常展示并可选
- **AND** 共享工作区提示不列出 RSI 群

### Requirement: 交付证据绑定（待评审）

每次阶段推进 MUST 引用该交付项本阶段的有效证据。合入和生产发版 MUST 有针对当前候选的人类批准。

#### Scenario: 同模块改动更新 PR head

- **GIVEN** A 的旧 head 已通过 CI，B 先合入，A 随后解冲突并更新 head
- **WHEN** 维护者检查 A 的合入资格
- **THEN** 系统要求重新验证 A 的当前候选并重新审批当前 head
- **AND** 旧通过记录可追溯但不计入当前门禁

### Requirement: 未决操作恢复（待评审）

外部操作结果未知时，系统 MUST 先与权威来源对账，并在确认结果前阻止重复执行。

#### Scenario: 合入请求超时后服务重启

- **GIVEN** 已记录合入意图但请求超时，GitHub 已完成合入
- **WHEN** 服务重启并对账
- **THEN** 记录 GitHub 已确认的合入提交
- **AND** 不重复发起合入
