# R2-A 聚焦独立交叉复核（OpenCode）

复核者：OpenCode（Go `deepseek-v4.1-flash`，仅 OpenCode Go 调用）。
性质：对 Codex 已冻结 R2-A 的独立交叉复核，**不是作者自审，也不是用户终审**。
范围：仅本轮已记录的小规模 CPU Triton 解释器基础验证；不做性能优化、不扩展穷尽边界、不运行 NPU/950DT。

## 1. 独立命令与实际结果

```sh
cd /workspace/work/cannbench-runtime
TRITON_INTERPRET=1 python -m pytest tests/test_r2_a.py -q -s
```

- 退出码：**0**
- 实际计数：**22 passed**（编辑前复跑 `22 passed`；加入 DynamicQuant scale 本地断言后再次复跑 `22 passed in 10.45s`）。
- 解释器打印：`dynamic_quant scale MERE=0, MARE=0`。
- 补充静态审计（只读）：

```sh
python tools/audit_candidates.py
```

退出码 **0**，`missing=[]`、`errors=[]`。审计工具自述仅静态清单检查，不证明语义、执行或 950DT 兼容。

## 2. 源码与测试 SHA-256

15 题候选源码与 `evidence/r2_a.md` 报告值**逐项一致**（本轮未修改候选源码/契约）：

| 算子 | 复核 SHA-256（= 报告值） |
| --- | --- |
| `dynamic_quant` | `9e58405a3383bae09b67856ea1a0a27c00fe3c9c7e625647e931770cb01064cb` |
| `add_rms_norm_dynamic_quant` | `c9bbbb9cb7055bf43a22d87beaa966cb42568304b905b16eeccc61b574a6eba5` |
| `dequant_swiglu_quant` | `5523ae58113373f2c77c2f8916bda58a7ee13a7d7b28b6c97b0d9ae70597d597` |
| `grouped_matmul` | `a0855192b7ca44d6e8e86ddf6f1947f5aa0e32ebc6f4385a51ad0dc7c8039c62` |
| `q4_0_dequant_matmul` | `2ec4dd688d7e72a6a65edac56a3b42144660463fb1d45986065a73c5018c9aa3` |
| `quant_matmul` | `66a1b79e38cd11b003a347d4f002b8dabb7bffc8fcbd1009491d2f31fca3ad54` |
| `weight_quant_batch_matmul` | `10ba3bae8a9577d0793c1b8849b57a7ed4514048854b825b0c0807cb3a628e89` |
| `dynamic_mx_quant` | `d92bf2346b3699ed431e31d416da6e9a66f6504bee65d169039246cd1505cd95` |
| `grouped_matmul_swiglu_quant` | `e7fa5373a9cdada2f97fe8a001ee51fbf4cc232c601d724412ba695a2ea1c585` |
| `engram_gate_fusion` | `6b74f913ea39e95b2d816d24e30d9f794fee3976242cd70e8aa78531cc9c825c` |
| `mhc_post_grad` | `c9c045f8048d8065fc56c6954c82f58ff66a6556a0cfc495d4d76648115c7484` |
| `mhc_sinkhorn` | `0820d0de1eb43bd33c8b0fd3776023e890c6545e8d755cbb9aa7a82174f8b626` |
| `moe_gating_top_k_softmax` | `1d0728650754f4b4e698a64d418649dac31ee0040ede0fd044edece85c5e772b` |
| `moe_re_routing` | `95ca94f4839e964b6c65c885b3d4d776fdd8fc60c5ac8f24ef7cb2b972371f4f` |
| `tensor_program_vm` | `ef1ca4cee4a20aeac26951260453e35c00c4e73dbe15fb111b931900965a2ac6` |
| `cann_bench/_r2_a_matmul.py` | `8b880b58ede57b769af5d8d20c46674122f283ccccfa3f7a2fbf66a092be617c` |
| `cann_bench/_r2_a_quant.py` | `1c8d8276f0d1dbdbe8d4c8f51cf62fa60dc6855dc9e729dbcb50c200133cb4a8` |

测试文件在本轮被复核者**新增一条本地回归断言**，故 SHA 变化：

| 测试文件 | SHA-256 |
| --- | --- |
| `tests/test_r2_a.py`（Codex 冻结报告值） | `26b6903fcd40bcf75285c2c51de02966649dc8a49f8026846c27b911d18e7a71` |
| `tests/test_r2_a.py`（本轮复核编辑后） | `e31789574be4c607b58d749994a27fd8eb0f01ae666a36db96fcf4533261e5ec` |

## 3. DynamicQuant FP32 scale 专项

发现：原测试对 `dynamic_quant` 的第二个输出（FP32 `scale`）只打印 `MERE/MARE`，**没有幅值断言**；虽然 `_compare` 已检查其 shape/dtype 及 NaN/Inf 位置，但 scale 数值错误不会被判失败。

独立复现（解释器直接对照原 Golden，确定性小输入）：

- 题目 2×2 FP16 输入：`scale` 实际值 `[0.0078740157, 0.0019685039]`，与 Golden **逐位相等**，最大绝对差 `0.0`。
- 额外 2×1×5 BF16 输入（含零/负值）：`scale` 与 Golden **逐位相等**。
- 确认既有 `MERE=0, MARE=0` 事实可复现。

处理：仅在 `tests/test_r2_a.py` 的 `dynamic_quant` 分支追加一条**本地确定性回归断言** `rel.max() == 0`，并在注释中明确这是本地回归要求、**不是 README/operator.json 公布的官方阈值**（题目未公布该 FP32 scale 的通过门限）。未放宽任何既有阈值，未修改候选源码或契约。

## 4. 测试判据与公开契约核对

| 算子 | 测试判据 | 公开契约 | 结论 |
| --- | --- | --- | --- |
| `dynamic_quant` | y：int8 绝对差 ≤1；scale：shape/dtype/NaN/Inf + 本地 exact0 回归 | int8 阈值 1.0；scale 无公布门限 | 一致（scale 为本地回归，非官方阈值） |
| `add_rms_norm_dynamic_quant` | y int8 ≤1；xOut fp16 `2^-10/10x`；scale fp32 `2^-13/10x` | README 同表 | 一致 |
| `dequant_swiglu_quant` | y 差≤1 且非零占比 <1e-3；scale rtol 1e-3/atol 1e-5 | README 同 | 一致 |
| `grouped_matmul` | 按输出 dtype 的 MERE/MARE | README 同表 | 一致 |
| `q4_0_dequant_matmul` | 按 fp16/bf16 MERE/MARE | README 同表 | 一致 |
| `quant_matmul` | fp16 `2^-10/10x` | README FLOAT16 同 | 一致 |
| `weight_quant_batch_matmul` | fp16 `2^-10/10x` | README 同表 | 一致 |
| `dynamic_mx_quant` | y 与 mxscale 均按 uint8 逐字节相等 | README mismatch=0 | 一致（更严格到逐字节） |
| `grouped_matmul_swiglu_quant` | y int8 ≤1；scale fp32 `2^-13/10x` | operator.json int8=1；README FLOAT32 `2^-13` | 一致（未比 operator.json 的 0.001 更松） |
| `engram_gate_fusion` | output/state bf16 `2^-7/10x` | README BFLOAT16 同 | 一致 |
| `mhc_post_grad` | 四个输出按各自 dtype `2^-10/2^-13` | README 同表 | 一致 |
| `mhc_sinkhorn` | fp32 `2^-13/10x` | README 同表 | 一致 |
| `moe_gating_top_k_softmax` | y 按 dtype；indices int32 精确；row_idx int32 精确并核对 stride | 契约 compare/index 规则 | 一致 |
| `moe_re_routing` | y/z 按 dtype；idx/total int32 精确 | README/契约 | 一致 |
| `tensor_program_vm` | fp32 `0.0001/10x` 专项 | operator.json/README 专项 | 一致 |

shape/dtype：`_compare` 对每个（含列表递归）输出都断言 `shape` 与 `dtype`；仅 `moe_gating_top_k_softmax` 的 `row_idx` 额外核对非连续 stride，符合契约。
NaN/Inf：浮点输出分支逐项断言 `isnan/isposinf/isneginf` 位置一致。**但本轮所有小输入均为有限值**，题目公开的 NaN/±Inf 特殊语义（尤其 `dynamic_quant` 的 NaN/Inf token 行为）未被这些用例触发，仍属未验证范围。

## 5. 空实现 / Torch 凑数检查

- `tools/audit_candidates.py`：`errors=[]`、`missing=[]`，无 wrapper 级 Torch 计算、Golden 导入、占位或禁止的布局/转换调用。
- 人工复核 15 题：张量计算均在 Triton kernel（`quant_rows`、`matmul`、`_mx`/`_pack`、`_activate`、`_gate`/`_conv`、`_grad`、`_sinkhorn`、`_route`、`_permutation`/`_gather`、`_vm`）。Torch 仅用于 `empty/empty_strided/broadcast_shapes`、视图/切片与 shape/stride/dtype 读取。
- 动态输出/校验所需的少量标量同步（`group_list[i].item()`、`valid.item()`）仅用于分配、切片或前置校验，不把候选主计算搬回 CPU。

## 6. 退回项与非阻塞观察

**退回项：无**（未发现违反公开契约、需修改候选源码的实际错误；本轮不要求修改）。

非阻塞观察（受“暂缓穷尽边界”限制，仅记录，不作为本轮退回）：

1. `weight_quant_batch_matmul` 在反量化时把 `(w+offset)` 与 `(w+offset)*scale` 中间结果按激活 dtype 舍入后再累加，而 Golden 在 fp32 中完成；当前小形状在阈值内，但大 K/极端 scale 的误差未验证。
2. `dynamic_mx_quant` 未显式拒绝“FP8 + 非 rint”组合（契约声明该组合不支持）；对合法输入无影响，非法组合行为未验证。
3. `grouped_matmul` 的 `split_item=2/3`、空组、Tensor `group_list` 的 slice 分支，以及 `moe_re_routing` 的多种 dtype、`tensor_program_vm` 的长程序/NaN/Inf 均未在本轮测试内。
4. `dynamic_quant` 的 NaN/±Inf token 语义未触发验证。

## 7. 限制

- 仅 CPU `TRITON_INTERPRET=1` 解释器、缩减形状；**不是 950DT/NPU 结果，无性能结论**。
- 未做完整公开尺寸、剩余 dtype/可选项组合、极值与 NaN/Inf 矩阵、Triton-Ascend 编译。
- 未截图（截图工具不可用），缺失如实记录；未联网、未读凭据、未 git/push、未官方提交、未 NPU 评测、未委派。
- 本轮编辑仅 `tests/test_r2_a.py` 的 DynamicQuant scale 断言与新增本证据文件；候选源码、契约、其他批次、其他证据未改。
