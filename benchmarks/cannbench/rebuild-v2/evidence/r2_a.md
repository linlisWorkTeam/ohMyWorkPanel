# R2-A 基础实现与 CPU 冒烟验证

本批交付 15 个独立候选模块和两个批内 helper。候选张量计算在 Triton 内核中执行。分组拆分使用累计边界生成输出视图，重路由使用内核生成的计数校验标记决定是否进入 gather。

最终命令

```sh
TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r2_a.py -q -s
```

退出码 **0**，**22 passed in 7.37s**。下表 SHA-256 对应本次运行源码。

| 算子 | 通过 / 失败 | 小形状范围与说明 | 候选源码 SHA-256 |
| --- | --- | --- | --- |
| `dynamic_quant` | 1 / 0 | FP16 转置 2×2，INT8 允许绝对误差 1；FP32 scale 的 MERE/MARE 均为 0，README 未公布 scale 阈值 | `9e58405a3383bae09b67856ea1a0a27c00fe3c9c7e625647e931770cb01064cb` |
| `add_rms_norm_dynamic_quant` | 1 / 0 | FP16 1×4，FP32 gamma；核对三个输出 | `c9bbbb9cb7055bf43a22d87beaa966cb42568304b905b16eeccc61b574a6eba5` |
| `dequant_swiglu_quant` | 2 / 0 | 2×4，FP16 默认激活侧；INT32 左侧激活、双反量化系数与 smooth scale | `5523ae58113373f2c77c2f8916bda58a7ee13a7d7b28b6c97b0d9ae70597d597` |
| `grouped_matmul` | 2 / 0 | FP16 2×3，两个专家、转置权重和 bias，列表与 Tensor 累计值各一次，split_item=0 | `a0855192b7ca44d6e8e86ddf6f1947f5aa0e32ebc6f4385a51ad0dc7c8039c62` |
| `q4_0_dequant_matmul` | 2 / 0 | FP16/BF16 2×64，N=3，两块/行，非连续打包权重；本次新源码关闭 FMA 后重新对照 | `2ec4dd688d7e72a6a65edac56a3b42144660463fb1d45986065a73c5018c9aa3` |
| `quant_matmul` | 1 / 0 | INT8 2×2×3 与 3×2 广播，offset、pertoken、INT32 批 bias，FP16 输出 | `66a1b79e38cd11b003a347d4f002b8dabb7bffc8fcbd1009491d2f31fca3ad54` |
| `weight_quant_batch_matmul` | 1 / 0 | FP16 1×3 与 INT8 3×2，scale、offset、bias | `10ba3bae8a9577d0793c1b8849b57a7ed4514048854b825b0c0807cb3a628e89` |
| `dynamic_mx_quant` | 4 / 0 | FP16 2×4，四种目标格式、尾轴和非尾轴、三种舍入模式及负零；输出按字节比对 | `d92bf2346b3699ed431e31d416da6e9a66f6504bee65d169039246cd1505cd95` |
| `grouped_matmul_swiglu_quant` | 1 / 0 | INT8 2×2，两个专家、N=4，两个量化输出 | `e7fa5373a9cdada2f97fe8a001ee51fbf4cc232c601d724412ba695a2ea1c585` |
| `engram_gate_fusion` | 1 / 0 | BF16 1×2×1×4，K=2、dilation=2，带输入缓存，核对输出和新缓存 | `6b74f913ea39e95b2d816d24e30d9f794fee3976242cd70e8aa78531cc9c825c` |
| `mhc_post_grad` | 1 / 0 | FP16 1×2×2×5，上游与非连续 x、广播 FP32 h_res，四个梯度 | `c9c045f8048d8065fc56c6954c82f58ff66a6556a0cfc495d4d76648115c7484` |
| `mhc_sinkhorn` | 1 / 0 | FP32 非连续 2×3×3，3 轮 | `0820d0de1eb43bd33c8b0fd3776023e890c6545e8d755cbb9aa7a82174f8b626` |
| `moe_gating_top_k_softmax` | 1 / 0 | FP16 1×2×3，k=2，finished 专家 sentinel 和 row_idx stride | `1d0728650754f4b4e698a64d418649dac31ee0040ede0fd044edece85c5e772b` |
| `moe_re_routing` | 2 / 0 | FP16 非连续 6×2，两个 rank 和两个专家，带/不带 per-token scale | `95ca94f4839e964b6c65c885b3d4d776fdd8fc60c5ac8f24ef7cb2b972371f4f` |
| `tensor_program_vm` | 1 / 0 | FP32 3×3 非连续寄存器，8 条指令覆盖所有 opcode、依赖及原位目标寄存器的 ROLL | `ef1ca4cee4a20aeac26951260453e35c00c4e73dbe15fb111b931900965a2ac6` |

| 辅助文件 | SHA-256 |
| --- | --- |
| `cann_bench/_r2_a_matmul.py` | `8b880b58ede57b769af5d8d20c46674122f283ccccfa3f7a2fbf66a092be617c` |
| `cann_bench/_r2_a_quant.py` | `1c8d8276f0d1dbdbe8d4c8f51cf62fa60dc6855dc9e729dbcb50c200133cb4a8` |
| `tests/test_r2_a.py` | `26b6903fcd40bcf75285c2c51de02966649dc8a49f8026846c27b911d18e7a71` |

## 精度判据与诊断

- 浮点输出采用各 README 的 MERE/MARE 与 dtype 阈值，DequantSwiGLUQuant 使用单独公布的 scale 容差和 INT8 偏差占比，TensorProgramVM 使用单独公布的 dtype 阈值。DynamicQuant 的 FP32 scale 只记录公开指标实测值。AddRmsNormDynamicQuant 和 GroupedMatmulSwigluQuant 的 INT8 阈值取自相应 `operator.json`，补齐 README 未列出的整数阈值。路由索引逐元素核对。
- 首次使用相同环境运行 `TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r2_a.py -q`，退出码 1，13 通过、8 失败。四项 MX、一项 Sinkhorn 和一项 TopK 触发解释器不支持 `tl.max(..., propagate_nan=...)`，两项重路由触发解释器对数据依赖 `range` 的标量转换异常。候选源码分别改用显式 NaN 传播和设备端循环，原精度断言未为这些错误放宽。

## 验证范围

完整公开尺寸、剩余 dtype/可选项组合、极值和 NaN 矩阵、TopK 并列、MX 全零/次正规块、mHC 长归约和 VM 长程序未验证。矩阵乘采用按输出元素归约的基础实现，QuantMatmul 的 INT8 点积使用整数累加，反量化及后处理使用 FP32。Triton-Ascend 编译、VM 同步在目标后端的行为、950DT、性能、交叉复核及用户终审均待完成。真实截图缺失。
