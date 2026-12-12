# CANNBench 重建与只读反馈 Runtime

## Problem

旧环境中的 CANNBench 60 题交付和框架补丁无法取回。上一轮调度主要通过外部任务桥完成，面板原生运行记录缺失，无法据此证明平台自身的执行闭环。

## Scope

在轨道 A（工作群）与 E（质量证据）实现 ohMyRsiAgent 只读观察 Runtime、按群授权的反馈查询与附件下载。以 linlisWorkTeam 的真实原生 CLI 任务运行验证功能，并在同一 PR 保存 CANNBench rebuild-v2 源码、契约、报告和交付摘要。

Codex 管理，OpenCode 与 DeepSeek Harness 执行，ohMyRsiAgent 观察。OpenCode Go 固定使用 DeepSeek V4.1 Flash。先以单题通过完整流程，再分批扩展 60 题。

## Evidence and review

每轮关联群、消息、原生 task_run、任务、领取标识、前后源码 SHA-256、测试命令/退出码及作者来源。修订后旧批准失效。指导者首审、用户终审。观察者没有模型凭据及执行/写回权限；观察结果不能被描述为自主学习已验证。

## Compatibility

保持现有 Tauri IPC 与 SQLite schema 兼容，优先投影既有运行和消息记录。新增 Web 读取接口继承群成员授权。附件下载绑定消息中的交付项，拒绝路径穿越、符号链接逃逸与跨群访问。不得将密钥、CLI 登录态或原始数据库归档到公开 Git。

## Delivery

PR #25 保持统一交付入口。保留旧恢复清单，新文件明确标为重建版。每个通过检查的阶段提交并推送，回读远端提交；阶段日志与最终验收结论分开记录。生产发布、官方评测提交均不包含在自动批准范围内。
