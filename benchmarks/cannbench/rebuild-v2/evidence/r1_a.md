# R1-A 批次证据（OpenCode）

日期：2026-12-11
范围：`swi_glu, arg_max, cross_entropy_loss, cummin, gather, gcd, rms_norm, scatter, softmax, unsorted_segment_sum, strided_slice, top_k, transpose, unique, linear_cross_entropy`（15 题）
模型：OpenCode Go `deepseek-v4.1-flash`（本任务仅该模型）

## 结论

- 本批 15 题均有独立 `cann_bench/<function>.py`，张量计算在 Triton 内核内完成；Torch 仅用于分配、读取 shape/stride/dtype/device、以及测试中的 Golden 参考。
- 新增 `tests/test_r1_a.py`：每题至少一个很小的 CPU Triton 解释器 vs 未修改 Golden 的 smoke，共 15 个测试。
- 本轮新增实现 6 题：`cross_entropy_loss, scatter, unsorted_segment_sum, top_k, unique, linear_cross_entropy`；其余 9 题为上一轮已落盘模块，本轮只在其 smoke 暴露问题时修正（本轮未改动）。
- 未修改 `cann_bench/__init__.py`、`exp.py`、其他批模块、任务契约、其他证据。
- 仅 CPU Triton 解释器、缩减 shape；**不是 950DT/NPU 结果，无性能结论**。

## 实际命令与退出码

```
TRITON_INTERPRET=1 python -m pytest tests/test_r1_a.py -q
# 15 passed in 10.20s
# exit code 0

python tools/verify_snapshot.py
# Verified: 60 operators, 1200 public cases, 240 SHA-256 file digests
# exit code 0
```

## 逐题状态

| 函数 | 模块 | 本轮 | smoke 覆盖（缩减 shape 示例） | 结果 |
|---|---|---|---|---|
| swi_glu | `cann_bench/swi_glu.py` | 已有 | (2,4) dim -1/1；非连续转置 (6,3) dim0；fp16/bf16/fp32 | PASS |
| arg_max | `cann_bench/arg_max.py` | 已有 | (3,5) dim 0/-1 × keepdim；fp16/fp32/int32 | PASS |
| cummin | `cann_bench/cummin.py` | 已有 | (3,5) dim 0/-1；values+indices；fp16/fp32/int32 | PASS |
| gather | `cann_bench/gather.py` | 已有 | x(4,5), idx(2,3) dim1；idx(2,5) dim0；fp16/fp32/int32 | PASS |
| gcd | `cann_bench/gcd.py` | 已有 | (2,2) 含 0/负值；广播 (3,1)x(1,2)；int32/int64 | PASS |
| rms_norm | `cann_bench/rms_norm.py` | 已有 | (2,5), gamma(5)；fp16/bf16/fp32 | PASS |
| softmax | `cann_bench/softmax.py` | 已有 | (3,6) dim 0/-1；fp16/bf16/fp32 | PASS |
| strided_slice | `cann_bench/strided_slice.py` | 已有 | (4,5,6) 多元正步长切片 | PASS |
| transpose | `cann_bench/transpose.py` | 已有 | (2,3,4) perm [0,1,2]/[2,0,1]/[2,1,0] | PASS |
| cross_entropy_loss | `cann_bench/cross_entropy_loss.py` | **新增** | (3,4,2) mean/sum/none；含 ignore_index；soft-label mean；fp16/bf16/fp32 | PASS |
| scatter | `cann_bench/scatter.py` | **新增** | 1D/2D/3D，dim 0/1，None/add/amin/amax/multiply，含 int32/int64 | PASS |
| unsorted_segment_sum | `cann_bench/unsorted_segment_sum.py` | **新增** | (6,3) 5 段；(4,2,2) 3 段（含空段）；fp16/bf16/fp32/int32/int64 | PASS |
| top_k | `cann_bench/top_k.py` | **新增** | (3,6) k=2/3 dim 0/1 largest True/False；int8/uint8/int32/int64 | PASS |
| unique | `cann_bench/unique.py` | **新增** | (2,4) 含重复；return_inverse True/False；7 种 dtype；重建校验 | PASS |
| linear_cross_entropy | `cann_bench/linear_cross_entropy.py` | **新增** | (4,5)x(6,5) mean/sum；含 ignore_index；fp16/bf16/fp32 | PASS |

## 源码 SHA-256（本轮结束时）

```
7d7fceea067d675ece178f4973edf3b3304127752ab1e5d96955dff4dd47ce75  cann_bench/swi_glu.py
27df53d4f3c0c8b8f8466fee54d7b053dc1c620e4094dee435e22ad7b112589f  cann_bench/arg_max.py
72cf3d4867315e091dcc82cfe05368f3ff216dd8e06a805e4c11849792d9f092  cann_bench/cummin.py
9704282135ae33e6faa93f6ebea406620fd1a87e4f0621fa801df96bb3906da8  cann_bench/gather.py
5c9451ddccd053a79683c5883b1dde61426bbd2ac7a46ccfa423ffd3260e145d  cann_bench/gcd.py
bc5d71eb78c49621258a8b5d33486e9f1500535b2e7ecc8e15481f30e483a429  cann_bench/rms_norm.py
e638f676ecbf1846676fbd7f0577649c29fc82ff27b11d75a5bf035093fe5002  cann_bench/softmax.py
62f3b896ffc11de9b9e9cd0d67268966e29da9283040e274b19e9b47313a4cfb  cann_bench/strided_slice.py
9bfa05791be70e6021495102febcbdbe2d9e15741aef3e9356f53235b5bc7dca  cann_bench/transpose.py
241f31bd6304d90cad9acc39662ef6b2f3890e353f575f185ece171f6c6008d6  cann_bench/cross_entropy_loss.py
b750894928502366b139ee9ca06641eb83bd55cc2e6d5c0ef317a26113897371  cann_bench/scatter.py
42e5c7ce7ebcf07a414c836c2116e2ca2659212274d79eeb34d32b2bfa355271  cann_bench/unsorted_segment_sum.py
cf7244dd4a53e01654fa57fa449a5054c44408afdb459269353b81b011f95f4c  cann_bench/top_k.py
c70f0409c637917d466e5e30043325e457c3294fe2ee90788d1db0130c6270a9  cann_bench/unique.py
e964ea57669ff99457ff0d5c04836e920e7c74e7ac529a4548e46768c838503d  cann_bench/linear_cross_entropy.py
b44f03d55eb39082f80e03b0d768fabb882684f93c0ccbbe8f6eb32f094fa5c2  cann_bench/_r1_a_common.py
2f8a0201ec27f1461a5c9bc086f711870475ae645450c9940273e8e57e03d495  tests/test_r1_a.py
```

## 实现要点

- `cross_entropy_loss`：按 channel-first 将 dim1 视为类别维，逐“行”在线求 max/logsumexp，支持 hard/soft 标签、`none|mean|sum` 与 `ignore_index`；soft 标签不走 ignore_index（与 Torch 一致）。
- `scatter`：None/update、add、amin、amax 用“复制 data + 按 updates 散射（add/amin/amax 用原子操作到 f32/int64 shadow 再回写）”；multiply 用逐输出元素沿 dim 扫描 indices/updates 的朴素 gather-reduce。
- `unsorted_segment_sum`：按 data 元素散射原子累加到 f32/int64 shadow（fp16/bf16 升 f32 累加），再回写目标 dtype。
- `top_k`：每个“行”整维载入，迭代 k 次取未选中最大/最小并记录原索引；NaN 映射为 `+inf`（与 Torch 将 NaN 视为最大一致，已在小例中比对）。
- `unique`：三内核——计算首次出现标志、统计唯一数（同步为主机标量仅用于分配）、按“不同且更小值个数”求排序秩并写 y/inverse。
- 所有内核使用字面量/`tl.constexpr`；`cross_entropy_loss` 与 `linear_cross_entropy` 启动带 `enable_fp_fusion=False`。

## 未验证 / 风险（诚实记录）

1. **仅 CPU Triton 解释器 + 缩减 shape**：不是 950DT/NPU 结果，也不是性能结果；未做离线 CUDA/Ascend 编译探针。
2. **unique 为 O(n²) 朴素实现**：公开用例规模（最高约 1.6e7 元素）不可运行；当前只保证小 shape 正确性，性能/可用规模未验证。NaN 的 unique 语义未支持（探针中与 Torch 不一致，已记录）。
3. **scatter multiply** 为逐输出元素沿 dim 扫描，复杂度 O(out×indices.size(dim))，公开大规模不可运行；其余 reduce 走原子散射。
4. **top_k** 每行整维载入并迭代 k 次，大规模/大 k 性能未验证；全等值或极端哨兵值（`-inf`/int64 极值）并列时选择次序未验证。NaN 小例与 Torch 一致。
5. **scatter update 重复索引**：非确定性 last-writer（与 Torch `scatter_` 同类）；官方 update 用例经 `get_input` 归一为唯一索引，本批未专门测试重复索引的确定性。
6. **scatter amin/amax 的 NaN 传播** 与 Torch 精确语义未验证（本批未测 NaN 归约）。
7. **bf16 输出** 依赖 `_r1_a_common` 的内核内 RNE 舍入；CPU 解释器与硬件后端在极端次正规值上仍可能有差异（沿用上一轮记录）。
8. `cross_entropy_loss` 的 soft-label 与 rank>2 组合仅做了小 shape smoke；`ignore_index` 对 soft 标签不生效（与 Torch 一致）。
9. 未运行 R1-B 或 `exp` 测试；未 git/push、未联网、未读凭据、未官方提交、未触发 NPU 评测。

## 开发过程中的失败记录（非最终测试）

- 首轮 `scatter` 探针在 axis 为最后一维时索引错误（apply 内核漏加轴坐标、multiply 内核漏加 data 轴偏移），修正后全部分支 maxdiff=0。
- `strided_slice` 测试最初尝试负步长，Golden 内部 `x[...]` 因 PyTorch 不支持负步长抛 `ValueError: step must be greater than zero`；改为公开用例使用的正步长后通过（负步长本身未验证）。
- 未为通过而放宽容差；最终 15 个 smoke 全通过。
