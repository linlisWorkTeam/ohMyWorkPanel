# R1-B (DSH) 15-candidate evidence — rebuild-v2 basic implementations

范围：`cann_bench/grid_sampler_3d`、`dilation_2d`、`nms`、`roi_align`、`fft_conv`、
`fused_causal_conv1d`、`embedding_hash_table_lookup_or_insert`（本轮新增），以及上一轮已落盘的
`image_resize_normalize`、`conv_2d`、`conv_3d_backprop_filter`、`depthwise_conv_2d`、
`aggregate_hidden`、`aggregate_hidden_grad`、`categorical_embedding_bag`、`scatter_block_update`。
本批共 15/15 个候选文件存在。未修改 `cann_bench/__init__.py`、`exp.py`、其他批次模块、任务契约或框架。

## 实际命令 / 退出码

```text
$ TRITON_INTERPRET=1 python -m pytest tests/test_r1_b.py -q
...............                                                          [100%]
15 passed in 21.39s
exit code 0
```

上一轮（仅 8 个旧模块、尚未新增本批 7 题）同一命令为 `8 passed`，退出码 0；本轮新增 7 个测试后为 15 passed。
所有结果均为 CPU Triton interpreter、缩小 shape 的 smoke，不是 950DT/NPU 结果，也无性能结论。

## 逐题测试状态

| # | function | smoke 覆盖（缩小 shape） | 状态 |
|---|----------|--------------------------|------|
| 1 | grid_sampler_3d | fp32 bilinear/nearest × zeros/border/reflection × align false/true，grid 超出 [-1,1]；fp16 nearest/zeros | 通过 |
| 2 | image_resize_normalize | fp16/bf16/fp32，3 组 out_h/out_w/align（含非连续缩放） | 通过 |
| 3 | conv_2d | fp16/bf16/fp32，stride/pad/dilation 两组 | 通过 |
| 4 | conv_3d_backprop_filter | fp16/bf16，groups=1/2 | 通过 |
| 5 | depthwise_conv_2d | fp16/bf16/fp32，stride/pad/dilation 两组 | 通过 |
| 6 | dilation_2d | fp16/fp32，SAME（含 stride/rate）与 VALID，NCHW 布局 | 通过 |
| 7 | nms | fp32，N=12，阈值 0.2/0.5/0.8，keep 索引与 Golden 全等 | 通过 |
| 8 | roi_align | fp16/fp32，sampling_ratio 2/1/auto(0)，aligned true/false | 通过 |
| 9 | fft_conv | fp32，B×D×L = 2×3×8、1×4×16 | 通过 |
| 10 | fused_causal_conv1d | fp16：3D、2D、residual 0/1、silu、conv_mode=1、单 block APC 前缀写、inplace 返回同一 x | 通过 |
| 11 | aggregate_hidden | fp16/bf16，mask/no-mask | 通过 |
| 12 | aggregate_hidden_grad | fp16/bf16，mask/no-mask，input/weight 梯度 | 通过 |
| 13 | categorical_embedding_bag | fp16/bf16/fp32，int32/int64 索引，mean/bias 组合 | 通过 |
| 14 | embedding_hash_table_lookup_or_insert | fp32/int64，命中/未命中/同 slot 冲突 first-insert-wins/filter_key 全 0 行，values 与 flags 全等 | 通过 |
| 15 | scatter_block_update | fp16/bf16/fp32/int8，负索引、非连续 input view | 通过 |

测试入口：`tests/test_r1_b.py`（每题至少一个 CPU interpreter vs 原 Golden 的对比；未调用 Golden 作为候选计算）。
`fused_causal_conv1d` 的内核按 Golden 语义在卷积结果、残差相加处按输入 dtype 做中间舍入，以匹配 Golden 的 half 物化。

## 源码 SHA-256

| 文件 | SHA-256 |
|------|---------|
| cann_bench/_r1_b_common.py | e42150e444bbf078a01a75c75854cba80740b9c90586c4f730d1254e755b2a6e |
| cann_bench/grid_sampler_3d.py | 20b422178b0b0e7fb477d9d219a0dd7488c867c7b0d26960fb15a0a999ef304d |
| cann_bench/image_resize_normalize.py | e8dc0b56445a39af943f1b95fa9438c8661e871a03f448e0555a28fd3365e184 |
| cann_bench/conv_2d.py | 06a7fcf1f869e98bd8b6bd8be277114780268a32fe644b3967e765426cac07d7 |
| cann_bench/conv_3d_backprop_filter.py | 936a05c65aa374dc6647ff2fdd410d7524f9f48e2930a93d416f9131df9c7122 |
| cann_bench/depthwise_conv_2d.py | 0784fa30fcae54b90b6859df3c8f3a155744959b30ac023bd5dd773618ac99ed |
| cann_bench/dilation_2d.py | 4d081a18f25a5ef9fa68cb5fe3078f3f4285d6955424055ce2432623c1567d92 |
| cann_bench/nms.py | 14bf7d2b764f8849549c6dac235270d3e9f03f24cbc29f2b6c16279363ecea77 |
| cann_bench/roi_align.py | 46d092ffbf42cebed70d0b9f791f205734a6a77d11a551baf640f3ee4f39fcfd |
| cann_bench/fft_conv.py | 5dade52a5b390b17e4276b8130a215c555e388473d8f1a333b11ae70230dbc68 |
| cann_bench/fused_causal_conv1d.py | d94af7d3f9e30dc106732bb431cb6d0aabb690f6493735a3a3d63a048f71c563 |
| cann_bench/aggregate_hidden.py | 06559410b6a889194c88febdfae8a8abbd657378d79e91f4f3ad365a7df10918 |
| cann_bench/aggregate_hidden_grad.py | 0cee9e2a381cb1d593cc889e750607b44cb953b7819baae8fe400103f538678c |
| cann_bench/categorical_embedding_bag.py | a7b86a63fa5d3b2789dc00159a7ee60b86987598e70c2df7b59cf22a86a3ab7b |
| cann_bench/embedding_hash_table_lookup_or_insert.py | e80586da0f3463abfaceac0c4194bdbf6dace1a4c236653bf509f21b7a80f66b |
| cann_bench/scatter_block_update.py | 83892007953b6a76c2bb1b074e63b13e252a6936b56ef220d29754720b8cdda0 |
| tests/test_r1_b.py | 95268aabc936c32f6ae9a1b042567df5ebc685348d6808279d1da0ed0423b3f7 |

## 未验证 / 风险（诚实记录）

- 仅 CPU Triton interpreter（TRITON_INTERPRET=1）缩小 shape；**不是** 950DT/NPU、不是官方评测、无性能数据。
- `fft_conv` 用等价的因果直接卷积（非 FFT）：数学等价、fp32 smoke 误差 ~1e-7，但公开 shape（L=8192/16384/3000）
  的 O(L²) 复杂度未测，预计很慢；大 L 数值/超时风险未验证。
- `fused_causal_conv1d`：仅测单 block APC 前缀写；多 block APC、`num_accepted_tokens` 偏移分支、
  `pad_slot_id` 跳过分支、大 D/长序列、非连续 x 未 smoke 验证；`run_mode`/`max_query_len` 按 Golden 仅作参数对齐。
- `nms`：O(N²) IoU 缓冲（N=4096 时约 64 MiB fp32）；分数并列时的 keep 顺序依赖 Golden 的 `sort` 语义，本实现按
  “分数高优先、同分按展平下标小优先”确定性 tie-break，未覆盖并列分数；`iou_threshold` 边界附近可能因 fp32 末位差异翻转。
- `grid_sampler_3d`：fp16 bilinear 与 PyTorch CPU half 中间精度存在约 1 ulp 差异（MERE 可到 ~2.5e-3），
  本批 fp16 只对 nearest/zeros 做了 Golden 对比，fp16 trilinear 未验证；reflection 按 PyTorch CPU 公式实现。
- `roi_align`：auto sampling 的循环上界取 H/W，假设 boxes 缩放后落在特征图范围内（Golden 的 get_input 保证）；
  越界/负 ROI 的 torchvision 特殊路径未验证。
- `embedding_hash_table_lookup_or_insert`：要求 keys 连续；非连续 keys 会显式抛 `ValueError`，未实现 strides 展平。
- 未做性能优化、未做大尺寸/穷尽边界；bf16 CPU interpreter 的转换差异仅在通用 helper 中做了 RNE，未逐题扩测。
- 未执行 git/push、网络、凭据、官方提交或 NPU 评测。
