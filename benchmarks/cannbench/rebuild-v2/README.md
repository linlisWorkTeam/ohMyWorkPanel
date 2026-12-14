# CANNBench rebuild-v2

[索引验收复盘](evidence/2026-12-14-index-checks.md)解释了为什么 MoE 的输入地址通过检查后，输出行号仍需单独复核。

2026 年 12 月 14 日的[标准评测与协作复核](evidence/2026-12-14-review.md)和[逐项摘要清单](evidence/2026-12-14-results.json)记录了独立验收与提交过程。[午间复盘](evidence/2026-12-14-noon.md)补充两份设备回执及测试误判的复查结果。[量化算子补测](evidence/2026-12-14-validation.md)记录了容差对照和大步长地址检查如何改变两次验收决定。

这是包含 60 题基础候选、公开契约、测试与复盘证据的新重建版。完整项目、手动提交和复盘三个 ZIP 位于 `delivery/`，逐包及逐源码摘要见交付清单。旧交付文件及 SHA-256 仍以 [原恢复记录](../../../docs/epitaph/2026-12-11-cannbench-rescue.md) 为准；新文件不能用于宣称旧原件已恢复。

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

当前包含 60 题公开契约和 60 个导出的基础候选。Exp 完成真实退回、修订与附件闭环，其余按四批实现并留存审查记录。完整本地结果与源码 SHA-256 见 [统一验证](evidence/final-local-validation.json)，已观察失败与未覆盖范围见 [已知限制](evidence/known-limitations.md)。不能据此声称全部官方用例通过。CPU 解释器、缩形 Golden 比较和 CUDA 离线编译不能替代 950DT 实测。指导者首审、用户终审后才能进行官方提交。

6749 分的版本、硬件、双集组成及 14000 目标边界见 [评分复核](evidence/scoring-assessment.md)。

具体实施与检查点见 [任务清单](../../../openspec/changes/0005-cannbench-observer-runtime/tasks.md)。

角色与首版范围见 [群协作角色](../../../docs/reference/cannbench-agent-roles.md)。静态工具 `python tools/audit_candidates.py --require-all` 核对导出覆盖、声明参数及部分禁止模式；它不证明数值、性能或目标设备兼容性。

## 使用与交付

在准备好 Torch、Triton、pytest、setuptools、wheel 和 build 的 Python 环境中：

```bash
cd benchmarks/cannbench/rebuild-v2
python tools/verify_snapshot.py
python tools/audit_candidates.py --require-all
TRITON_INTERPRET=1 python -m pytest tests -q
python -m build --wheel --no-isolation
```

三个包及摘要见 [交付目录](delivery/README.md)。手动提交包含 wheel 和候选源码，尚未上传官网。复盘包含真实最终回复、反馈、失败修订与实际框架补丁；不包含密钥、原始会话或私有推理。截图工具受阻，暂无图像。

Codex 临时承担 R2 实现已经用户短期授权；长期仍以团队分工为目标，详见 [团队运行复盘](evidence/team-operation-reflection.md)。
