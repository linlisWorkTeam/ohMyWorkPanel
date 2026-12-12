# 60 题首版技术首审聚焦复核

Gather 源码合规阻塞关闭，R2-A 独立复核依赖已满足。已复现的 R1-B 数值失败可作为已知限制随三包交用户终审，前提是附齐 DSH 跟进报告和用户代理随后生成的冻结版完整统一验证报告。[首审原报告](all60-admin-review.md)保留。

本轮只运行 Gather、静态审计和已知限制单测，只新增本报告。命令均从仓库根目录执行。

## Gather

[修订记录](gather-admin-revision.json)所列新旧 SHA-256 与文件实测一致。与[旧源码](revisions/gather-before-admin-review.py)逐行比较，唯一差异是 rank 0 的 `return x.clone()` 改为明确抛出 `ValueError`。公开 rank 1–8 的 Triton 路径未改，当前 Gather 无 Torch 复制残留，审计禁止列表已包含 `clone`。

- 当前源码 SHA-256 `f89e9a6b9028ec10e16c0ae98c10114ec3625484b2d0d9c4771a5e3b7e959289`
- 旧快照 SHA-256 `9704282135ae33e6faa93f6ebea406620fd1a87e4f0621fa801df96bb3906da8`
- R1-A 测试 SHA-256 `dbbb55bdff6675769d017696e8d040bb7648654f93ad9ca3a59c18647886ddaf`
- 静态审计工具 SHA-256 `9acb687f37ac70434ba0fc4993ada05700a8f656832a541528b205d74de83bf7`

```sh
PYTHONDONTWRITEBYTECODE=1 TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r1_a.py -q -k gather -p no:cacheprovider
PYTHONDONTWRITEBYTECODE=1 /workspace/work/rebuild/venv/bin/python tools/audit_candidates.py
```

Gather 退出 0，1 项通过、14 项未选中。测试对照原 Golden，覆盖 rank 2 的 `x=(4,5)`、`index=(2,3)/(2,5)`、轴 1/0、FP16/FP32/INT32 输入和 INT64 索引。静态审计退出 0，列出 60 个实现，`missing=[]`、`errors=[]`。

## R2-A 独立复核

[OpenCode 独立报告](r2_a-cross-review.md)记录缩减形状的 CPU Triton 解释器测试 22 项通过、退出 0。实测 15 个候选及两个 helper 的 SHA-256 与原批次报告和独立报告全部一致。当前测试 SHA-256 `e31789574be4c607b58d749994a27fd8eb0f01ae666a36db96fcf4533261e5ec` 与独立报告相符。DynamicQuant FP32 scale 的零误差断言有明确的本地确定性回归说明，公开契约未公布该输出的阈值。本轮核对独立证据，沿用报告中的用例规模与未验证范围。

## R1-B 已知数值失败

```sh
PYTHONDONTWRITEBYTECODE=1 TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_known_limits.py -q -rx --tb=short -p no:cacheprovider
PYTHONDONTWRITEBYTECODE=1 TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_known_limits.py -q -rx --tb=short -o xfail_strict=true -p no:cacheprovider --runxfail
```

正常运行退出 0，1 项 strict xfail。用 `--runxfail` 暴露底层断言后退出 1，唯一失败定位到测试第 72 行的 MERE 断言。实测 MERE 为 `0.002511379774659872`，高于原门限 `0.0009765625`。此前的 shape、dtype、NaN/Inf 掩码断言均已通过，导入和执行均完成。MARE 断言在该次运行中未到达。用例是 seed 0、FP16 输入 `(2,3,4,5,6)`、网格 `(2,3,4,5,3)`，复用第二次随机网格抽样并乘 1.3，三线性插值、零填充、`align_corners=False`。

- `grid_sampler_3d.py` SHA-256 `20b422178b0b0e7fb477d9d219a0dd7488c867c7b0d26960fb15a0a999ef304d`
- `tests/test_known_limits.py` SHA-256 `aa73904be4f6fc3d08153c759da7fe19a9bcdfecaeb8a11a8909c3fc4ef4bdb5`

复核时 `evidence/r1_b-review-followup.md` 尚未落盘。须由用户代理核对并随包附齐，保留卷积在同一 DSH 任务内自行修复的过程和 GridSampler 数值失败记录。

## 交付依赖与验证边界

用户代理随后运行冻结版完整统一验证，并随三包附上同一份报告。报告须对应实际打包的源码和测试 SHA-256，记录命令、退出码、规模、通过数与已知 xfail，并保留 LaCT 原严格诊断失败与公开判据通过的区分。源码变更后须按新 SHA 重新确认。当前证据覆盖缩减形状 CPU Triton 解释器和静态审计，完整公开用例、Triton-Ascend 编译、950DT 与性能尚未验证，真实截图缺失。用户终审待定。
