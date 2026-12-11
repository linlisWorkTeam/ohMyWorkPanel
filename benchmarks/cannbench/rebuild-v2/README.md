# CANNBench rebuild-v2

这是重新获取的公开题目契约与重建工作区，尚不是 60 题实现或可提交交付包。旧交付文件及 SHA-256 仍以 [原恢复记录](../../../docs/epitaph/2026-12-11-cannbench-rescue.md) 为准；新文件不能用于宣称旧原件已恢复。

## 来源与校验

题目从 CANNBench 官方公开 API 逐题读取，版本参数为 `2.1.1`。`task-manifest.json` 记录获取时间、逐题 URL、函数、级别、20 个公开测例及四份文件的 SHA-256。下载程序验证算子名、schema、Golden 顶层函数、测例所属算子与 1–20 编号。网站有时返回默认 Exp 说明，因此只采用匹配题目的说明，必要时明确标记从结构化 schema 生成。

Golden、题面及测例来自 CANN 官方项目，保留其版权信息，许可证见 [CANN Open Software License 2.0](LICENSE.upstream)。Golden 是数值参照，不能作为候选实现提交；下载过程不执行其代码。公开 API 内容与 GitCode 标签可能存在差异，不声称两者字节一致。

```bash
python benchmarks/cannbench/rebuild-v2/tools/snapshot_tasks.py
python benchmarks/cannbench/rebuild-v2/tools/verify_snapshot.py
python -m unittest discover -s benchmarks/cannbench/rebuild-v2/tools -p 'test_*.py'
```

快照刷新会更改摘要；刷新后必须重新审查、测试并提交。不得保存隐藏测例、登录态、密钥或原始会话。

## 验证边界

当前目录只有公开契约。后续候选源码、运行报告及打包结果必须分别记录，测试报告绑定源码摘要。CPU 解释器、缩形 Golden 比较和 CUDA 离线编译不能替代 950DT 实测。指导者首审、用户终审后才能进行官方提交。

6749 分的版本、硬件、双集组成及 14000 目标边界见 [评分复核](evidence/scoring-assessment.md)。

具体实施与检查点见 [任务清单](../../../openspec/changes/0005-cannbench-observer-runtime/tasks.md)。
