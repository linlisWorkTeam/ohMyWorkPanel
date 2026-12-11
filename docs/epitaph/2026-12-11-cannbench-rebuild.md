---
date: 2026-12-11
topic: cannbench-rebuild
branch: rescue/cannbench-v1-and-rsi-runtime
status: active
---

# CANNBench 重建版交接

## Built this session

用户决定从头重建，并要求阶段性上传 GitHub。继续使用 PR #25，原恢复清单及旧 ZIP 摘要保留；新成果标记为 rebuild-v2，不能冒充已核验的旧原件。

- 已读取用户分享的上一会话全部 24 轮记录。原始会话仅作本地上下文，不上传登录码、环境标识、内部路径或未脱敏全文。
- 新环境终端正常，`CodeBench_Token` 对 `GET /api/auth/me` 只读请求返回 HTTP 200；凭据不写入仓库。
- 已取得官方 GitCode `v2.1.1`，提交 `9ca3928dc27143b2490d8be6d1ed2c14dbaae15b`。网站版本标识、题集源提交和 Runner 提交分别记录，不能默认相同。
- 已核实 6749.0758 对应 `AscendTalker@CANNBot-DSL`、950DT、榜单版本 2.1、来源版本 2.1.1、60 个算子；标准集 3579.235461529515，隐藏集 3169.840342072175。查询时返回的首项 MUJICA 为 7023.1496。
- 源码 v2 权重为编译/运行 0.05、精度 0.20、性能 0.70、全例通过奖励 0.05；单算子每集封顶 120。标准集与隐藏集必须配对同一提交，按配对总分选择历史最佳。两集 60 题条件上限 14400，14000 为上限的 97.22%。该边界仍需与线上 Runner 实际规则对齐，不构成本团队预测成绩。
- 完整 `pnpm run test:gate` 已以退出码 0 结束：前端 220 项通过，Rust 320 项通过、3 项既有忽略；Clippy、双端构建及其他门禁均通过。M0 未更改应用行为；未声称已部署灰度或完成真实 CLI 执行。
- 已获取全部 60 题公开契约、1200 个公开测例；240 份文件的 SHA-256 校验通过，下载器 4 项回归测试通过。该目录尚无候选实现，不是可提交的 60 题项目。
- M0 已推送并回读远端 `28bdc6518b85a24be6878759566ec6af9e5e1a1d`；干净工作树上的 `pnpm run submit:ai` 退出码 0。
- M1 已实现只读数据库观察模块及按群授权 GET 接口；不创建 Agent/工作群、不接受执行或写回操作。5 项专项测试通过，完整门禁退出码 0（前端 220、Rust 325 通过及 3 既有忽略），独立 HTTP 灰度 16 项检查通过；灰度只使用合成用户且原生运行数为 0，不能作为真实 Agent 执行证明。
- M1 已推送并回读 `fba37591afc47b7daca0fb116d46547c415ea2cf`，提交后 `submit:ai` 退出码 0。
- M2 已实现消息附件发布、按群/消息授权下载、不可覆盖存储记录与 SHA-256 校验，聊天 UI 和桌面 IPC 支持下载。完整门禁退出码 0：前端 222、Rust 328 通过，3 既有忽略；合成 ZIP 的 18 项 HTTP 检查与实际下载摘要通过。浏览器工具仍返回运行环境错误，界面目视验收未完成，不得写成已通过。

- M2 已推送并回读 `2a8a8b0724cb96495071ef7612da45ac03575078`，提交后 `submit:ai` 退出码 0。
- M3a 建立真实 linlisWorkTeam 与本机管理员单任务入口，保留 Web Runner 隔离规则。完整门禁退出码 0（前端 222、Rust 330 通过、3 既有忽略）；OpenCode 与 DeepSeek Harness 已通过原生 `task_runs` 实际执行题集校验，并从各自工具记录独立核验。Codex 两次实际调用因 ChatGPT 凭据失效失败；用户完成设备登录后，第三次原生任务和实际工具校验均成功；DSH 首次重复插件注册失败后修复，失败运行均保留。只读观察接口已读到真实运行，Exp 闭环仍未完成。

- M3a 已推送并回读 `4470366d7ed5add18d52d73b794f3b4cbb34a687`，提交后 `submit:ai` 退出码 0。
- 用户将 GPT 明确设为用户代理，Codex 仍为群管理员。快速首版仍须 60 题基础实现与三个包，但暂停性能优化和穷尽边界测试，改按较大批次备份。
- Exp 原生闭环已走通：初版 139 项解释器测试通过，但离线编译失败；Codex 首审退回，OpenCode 修订后 140 项解释器测试与 6 种 CUDA 离线编译通过。阶段附件已实际下载验 SHA，原结果点踩、修订结果阶段点赞；不是用户终审或 950DT 验证。
- 用户要求真实宣传截图；两次桌面重连因平台网络策略错误失败。保留缺口记录，不能宣称已截图。

- M4/M5：60 题基础候选及 69 个包内 Python 文件整合，240 份契约摘要复核通过。冻结统一测试 211 passed、1 strict xfailed、11 warnings，退出 0；源码/测试运行前后摘要一致。GridSampler FP16 三线性插值为真实已知失败；DSH 另记录 nearest/reflection 差异。LaCT 原严格诊断失败仍保留，公开专用精度判据经 OpenCode 独立复核通过。
- Codex 临时承担 R2-A/R2-B，用户明确仅短期批准；两批由 OpenCode 独立复核。管理员发现 Gather 非公开 rank-0 的 Torch clone 路径，用户代理移除后复审关闭。长期团队分工与临时接管现象已记录，不能用难度不同批次对 Runtime 排名。
- 三个新交付 ZIP 已生成，wheel 与冻结源码一致、包内逐文件 SHA-256 复核通过；群内绑定最终复审回复并逐包实际下载验签。详见交付清单及下载记录。26 条原生运行保留 17 completed、7 failed、2 cancelled；失败/取消未重写为成功。
- 完整框架门禁通过（前端 222、Rust 330、3 既有忽略）。用户代理阶段接受首版基础范围，真实用户终审待定；未官网提交、未 NPU 评测。真实截图仍缺失。

## Key files

- [原恢复清单](2026-12-11-cannbench-rescue.md)
- [重建提案](../../openspec/changes/0005-cannbench-observer-runtime/proposal.md)
- [实施任务](../../openspec/changes/0005-cannbench-observer-runtime/tasks.md)
- [公开题集与逐文件摘要](../../benchmarks/cannbench/rebuild-v2/README.md)
- [评分条件与尚未核验项](../../benchmarks/cannbench/rebuild-v2/evidence/scoring-assessment.md)
- [只读观察接口](../reference/rsi-observer.md)
- [观察模块实现](../../src-tauri/src/operations/rsi/mod.rs)
- [附件交付契约](../reference/message-deliveries.md)
- [评分源码](https://gitcode.com/cann/cann-bench/blob/v2.1.1/src/kernel_eval/base/perf_metric.py)
- [配对计分规则](https://cannbench.com/updates/scoring-rules-optimization)
- [官方榜单](https://cannbench.com/leaderboard)

## Locked product decisions

- Codex 通过 ChatGPT 登录担任管理员；不改用 `Codex_Api` 计费路线。
- ohMyRsiAgent 为底层只读观察 Runtime，无执行、改派、重试、批准权限或模型凭据。
- linlisWorkTeam 群包含 Codex、OpenCode、DeepSeek Harness；所有 OpenCode Go 调用仅使用 `deepseek-v4.1-flash`。
- 指导者技术首审、用户终审；官方提交与 950DT 实测等待用户终审。
- 按用户最新要求合并较大的完成批次验证、commit、push 至 PR #25，并回读远端 SHA；不再逐小检查点上传。不能只保存本地或把 PR 元数据更新当成源码已上传。

## Known pitfalls

- 上一轮 597 条群消息主要是任务桥通知，原生 `task_runs` 为零。重建必须证明真实 CLI 经面板原生调度运行，而不是只有通知消息。
- 网站详情可能为不同算子返回同一份 Exp Markdown；逐题验证结构化 schema、Golden 函数和所属测例，不能以非空代替正确性。
- 网站文档的 20/30/50 与单题 100 分只是旧摘要；当前源码 v2 权重及超额分规则不同。
- 缩形数值测试、CPU Triton 解释器与 CUDA 离线编译都不等于 950DT 实测。
- 新源码 SHA 不得沿用旧测试批准。Q4 的 FMA 单次舍入差异要保留失败证据，由目标硬件确认。

## How to run / verify

按仓库要求运行 `pnpm run check:ai`、`pnpm run test:gate`，commit 后在干净工作树运行 `pnpm run submit:ai`。每份报告记录源码摘要、命令、环境、退出码、输入规模和未验证事项。

## Do not regress

保留 IPC、SQLite 和既有 Web 授权边界；新读取接口必须先验证群成员权限。附件只能从授权消息所引用的交付内容读取，不能接受任意服务器路径。保持生产服务与生产数据不变。

## Open follow-ups

1. 真实用户终审首版范围、三个交付包与已知限制；尚未官方提交或 NPU 评测。
2. 目标硬件编译、完整公开尺寸和精度验证，优先处理已观察数值问题及高复杂度算子。
3. 对齐线上 Runner 与评分源码，再评估 14000 目标；不以本地 smoke 推测分数。
4. 恢复截图/界面目视验收，并按团队运行复盘调整分工、任务粒度与超时。
