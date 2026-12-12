# CANNBench 首版 60 题管理员技术首审

## 首审结论

60/60 项候选已在共享包根导出，基础实现覆盖为 Exp 1、R1-A 15、R1-B 15、R2-A 15、R2-B 14。可作为缩小形状的本地基础候选供真实用户审阅。冻结三个终审交付包前，须关闭下列候选合规退回项并核对独立证据。真实用户保留终审权，当前阶段未授权官网提交和 NPU 评测。

- **候选合规退回**：[gather.py](../cann_bench/gather.py#L68) 的 rank-0 分支直接用 `x.clone()` 生成返回张量，违反包装层仅使用 Torch 分配与元数据的规则。静态工具未禁止方法式 `clone`。公开 README 的支持范围是 rank 1–8，基础冒烟未覆盖该分支。冻结前应去除 Torch 拷贝路径，维持公开 rank 范围内的行为，按修订后的源码哈希重新首审。本轮仅记录，源码未改。
- **R2-A 独立复核依赖**：原作者报告仅打印 DynamicQuant FP32 scale 误差。当前 [测试](../tests/test_r2_a.py) 已对转置 FP16 2×2 固定输入要求 scale 精确相等，属于本地回归，题面未公布 FP32 scale 阈值。须有 OpenCode 独立报告的实际命令、退出码及源码和测试哈希，管理员复跑只补充集成证据。
- **R1-B 已知失败备案依赖**：须取得 DSH 的原模式聚焦复现、严格 xfail 真实结果和失败指标，绑定候选源码哈希。xfail 应以数值断言实际失败为依据，意外通过或运行错误按实际结果记录。

## 批次验证和保留事实

| 批次 | 已记录证据与范围 |
| --- | --- |
| Exp | 用户代理接受的本地基础范围。缩小形状 CPU 解释器 140 项通过，CUDA sm80 离线编译 6 个变体成功，两个命令均退出 0。变体包括 FP16/BF16/FP32 的自然底和自定义底。GPU/NPU 均无实测，BF16 次正规值风险保留。[阶段验收](exp-guide-acceptance.md) |
| R1-A | 原始及标量修订后均 15 项基础通过。arg_max 和 softmax 已改用 Triton 写回标量，有限值、NaN、softmax ±Inf、合法与非法 dim 有回归。unique 的 NaN 语义已观察到与 Torch 不一致。[原报告](r1_a.md) · [修订](r1_a-revision.md) |
| R1-B | 15 项基础通过。fused_causal_conv1d 的 FP16 MERE 最初为 0.0009794660，超出 0.0009765625。执行者在同一原生任务内临时改用 FP32，再恢复 FP16 并修复中间舍入，最终 FP16 冒烟通过。历史失败摘录的命令经管道输出，无法从该摘录确认 pytest 进程退出码。grid_sampler_3d FP16 trilinear 已观察到数值不匹配，批次报告记载 MERE 约可达 2.5e-3，15 项通过中的 FP16 grid 用例仅覆盖 nearest/zeros。[批次报告](r1_b.md) · [历史失败](r1-b-review-failure.json) |
| R2-A | 15 题 22 项缩小形状冒烟，原作者报告退出 0。DynamicQuant scale 在该固定输入上的 MERE/MARE 均为 0。正式独立复核按上方依赖验收。[批次报告](r2_a.md) |
| R2-B | 原作者 18 通过、1 失败，退出 1。OpenCode 独立复现 LaCT FP32 Muon（seed=7，B=1、L=3、H=1、D=2、Dh=3、chunk=2），四个输出 shape、dtype、NaN/Inf 与 Golden 一致。最大 MERE 5.137983e-4、MARE 3.051349e-3，满足公开 0.001/0.01 门限。原自定 allclose（rtol=3e-5、atol=3e-6）仍在 `w1_out` 失败，原测试完整留存。独立复核按公开判据运行当前 R2-B 套件为 19 通过、退出 0，未执行官方 checker。[原报告](r2_b.md) · [独立复核](r2_b-cross-review.md) · [原测试](revisions/r2-b-strict-tests.py) |

完整公开尺寸、Triton-Ascend 编译、950DT 行为和性能均未验证。FFT 的直接卷积为 O(L²)，unique 为 O(n²)，NMS 有平方级缓冲，现有结果无法预测榜单成绩。保留的实现差距和未验证项包括 embedding hash 显式拒绝非连续 keys、ROI Align 自动采样的边界假设、NMS 并列次序、fused convolution 多 block APC 与偏移参数、LaCT FP16/BF16 Muon、部分 attention 布局和可选项，以及目标后端的 VM 同步。

R2 两批由用户授权临时接管。R2-B 独立复核来自 OpenCode，R2-A 也须由 OpenCode 独立完成。首轮 900 秒超时、阶段落盘与续跑条件见复盘。各批任务和条件有差异，速度数据不能用于 Runtime 排名。[团队运行反思](team-operation-reflection.md)

## 当前版本的实跑检查

- `python tools/audit_candidates.py --require-all > /tmp/cannbench-all60-audit.json`，退出 0。60 项，`missing=[]`、`errors=[]`，校验导出与 Golden 签名和默认参数，并扫 69 个候选包 Python 文件。现有 AST 规则覆盖直接 Torch 调用、Golden 导入及若干布局转换方法。补扫发现上述 `clone` 漏检，静态绿灯的覆盖范围以工具实际规则为准。
- `python tools/verify_snapshot.py`，退出 0。60 个算子、1200 个公开用例、240 个文件摘要一致。
- `PYTHONDONTWRITEBYTECODE=1 /workspace/work/rebuild/venv/bin/python -`（内联检查），退出 0。校验 `__all__` 中 60 个互异导出均可调用、与各子模块入口一致，并将本次审计的 68 个算子和 helper 哈希与各批报告逐个比对，全部一致。共享 `__init__.py` 哈希一并列在下方。
- 补扫命令 `rg -n '\.clone\(|\.detach\(|\.expand\(|\.repeat\(|\bpass\b|NotImplemented' cann_bench` 返回匹配，定位到 `gather.py:69` 的 `x.clone()`。

- 本轮集成冒烟使用下列命令，退出 0，**211 passed, 11 warnings in 119.04s**。仅运行五个既有缩小形状测试文件，计数为 140+15+15+22+19。警告来自 Exp 的特殊值、LSTM Golden 的 CPU 回退和 LaCT 原严格诊断。截止本次收尾，未找到 `evidence/r2_a-cross-review.md`、`evidence/r1_b-review-followup.md` 或 `tests/test_known_limits.py`，211 项不含待补的 grid xfail。

```sh
PYTHONDONTWRITEBYTECODE=1 TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest -p no:cacheprovider tests/test_exp.py tests/test_r1_a.py tests/test_r1_b.py tests/test_r2_a.py tests/test_r2_b.py -q
```

- 复跑 `python tools/audit_candidates.py --require-all > /tmp/cannbench-all60-audit-final.json && cmp /tmp/cannbench-all60-audit.json /tmp/cannbench-all60-audit-final.json`，退出 0，首尾两份审计 JSON 逐字节一致。

## 三包冻结状态

本轮交付技术首审记录。项目包、供用户审核的候选提交包及团队复盘包尚未生成。冻结时须使用同一份源码、匹配的 wheel 及补齐的证据，逐包校验文件清单和 SHA-256。Exp 阶段附件属于先前阶段。真实过程截图因平台报错 `application network policy is unavailable` 缺失，保留现有日志、运行 ID 和哈希作为可查证记录。[打包工具](../tools/package_delivery.py) · [截图状态](visual-capture-status.md)

## 当前 SHA-256

静态审计 JSON 摘要为 `85a1f5c11b853fe7fc9d591d93bdd70328d6626a8c0d218af9e665a125871612`。以下快照覆盖共享导出文件、60 个候选模块、8 个 helper 与本轮所用的五个测试。候选源码变动后，首审仅对以下快照有效。

```text
2beb56cadf9f921d546d03450907a0ead266a02f767878f5ed23c97213244631  cann_bench/__init__.py
b44f03d55eb39082f80e03b0d768fabb882684f93c0ccbbe8f6eb32f094fa5c2  cann_bench/_r1_a_common.py
e42150e444bbf078a01a75c75854cba80740b9c90586c4f730d1254e755b2a6e  cann_bench/_r1_b_common.py
8b880b58ede57b769af5d8d20c46674122f283ccccfa3f7a2fbf66a092be617c  cann_bench/_r2_a_matmul.py
1c8d8276f0d1dbdbe8d4c8f51cf62fa60dc6855dc9e729dbcb50c200133cb4a8  cann_bench/_r2_a_quant.py
2489c9cde80ab36ed1f1c525eb7ced366fb8f06dd72c75e3e7b53d75845835ff  cann_bench/_r2_b_attention.py
0c98df4986261331ffbc20f4ea26fb9ace8175adff0b57e93b9d35622fa86aa6  cann_bench/_r2_b_buffers.py
b3c8fb4bc44ab2988e267287a63f99fea937ab97600032a583e4d1683b77ea2d  cann_bench/_r2_b_matrix.py
a109938bcf7dbc1da1437a806d94b18ae68d6c565a431c20b3d3fd6ceb84ff77  cann_bench/_r2_b_validation.py
c9bbbb9cb7055bf43a22d87beaa966cb42568304b905b16eeccc61b574a6eba5  cann_bench/add_rms_norm_dynamic_quant.py
06559410b6a889194c88febdfae8a8abbd657378d79e91f4f3ad365a7df10918  cann_bench/aggregate_hidden.py
0cee9e2a381cb1d593cc889e750607b44cb953b7819baae8fe400103f538678c  cann_bench/aggregate_hidden_grad.py
eaaa4c959f564b590978f10cd937b63128022a42ff7b4b3434b4af658bf16824  cann_bench/apply_rotary_pos_emb.py
8f3861d48f708841550c14c7bbf56fc8e41e20f9da00b83a95c3b0fb7644163d  cann_bench/arg_max.py
ae5af81071b8ac6f21b4ceb8ff6065414b495c29008aef23c69e4e80f35abecf  cann_bench/attention_residual.py
a7b86a63fa5d3b2789dc00159a7ee60b86987598e70c2df7b59cf22a86a3ab7b  cann_bench/categorical_embedding_bag.py
8d833e43b864ac8d6175f5cbe4cb2744436cdb2e220e98e421fc5fbe97a3d666  cann_bench/compressed_sparse_attention_core.py
06a7fcf1f869e98bd8b6bd8be277114780268a32fe644b3967e765426cac07d7  cann_bench/conv_2d.py
936a05c65aa374dc6647ff2fdd410d7524f9f48e2930a93d416f9131df9c7122  cann_bench/conv_3d_backprop_filter.py
241f31bd6304d90cad9acc39662ef6b2f3890e353f575f185ece171f6c6008d6  cann_bench/cross_entropy_loss.py
72cf3d4867315e091dcc82cfe05368f3ff216dd8e06a805e4c11849792d9f092  cann_bench/cummin.py
0784fa30fcae54b90b6859df3c8f3a155744959b30ac023bd5dd773618ac99ed  cann_bench/depthwise_conv_2d.py
5523ae58113373f2c77c2f8916bda58a7ee13a7d7b28b6c97b0d9ae70597d597  cann_bench/dequant_swiglu_quant.py
4d081a18f25a5ef9fa68cb5fe3078f3f4285d6955424055ce2432623c1567d92  cann_bench/dilation_2d.py
d92bf2346b3699ed431e31d416da6e9a66f6504bee65d169039246cd1505cd95  cann_bench/dynamic_mx_quant.py
9e58405a3383bae09b67856ea1a0a27c00fe3c9c7e625647e931770cb01064cb  cann_bench/dynamic_quant.py
e80586da0f3463abfaceac0c4194bdbf6dace1a4c236653bf509f21b7a80f66b  cann_bench/embedding_hash_table_lookup_or_insert.py
6b74f913ea39e95b2d816d24e30d9f794fee3976242cd70e8aa78531cc9c825c  cann_bench/engram_gate_fusion.py
6ba8b68663e4f0d93414b79ff489859f3534a6fedf8f6814f6e9c2181095b8be  cann_bench/exp.py
5dade52a5b390b17e4276b8130a215c555e388473d8f1a333b11ae70230dbc68  cann_bench/fft_conv.py
a1811af529c8c8c11b09263bee0181353d4776a7ea571986f9488fe179f7c4e6  cann_bench/flash_attention_score_grad_enhance.py
d94af7d3f9e30dc106732bb431cb6d0aabb690f6493735a3a3d63a048f71c563  cann_bench/fused_causal_conv1d.py
9704282135ae33e6faa93f6ebea406620fd1a87e4f0621fa801df96bb3906da8  cann_bench/gather.py
5c9451ddccd053a79683c5883b1dde61426bbd2ac7a46ccfa423ffd3260e145d  cann_bench/gcd.py
9324d02bbc0bed73f7f9a9e2170160fa4bac44476f6d58e54c312963943d5b22  cann_bench/gqa.py
20b422178b0b0e7fb477d9d219a0dd7488c867c7b0d26960fb15a0a999ef304d  cann_bench/grid_sampler_3d.py
a0855192b7ca44d6e8e86ddf6f1947f5aa0e32ebc6f4385a51ad0dc7c8039c62  cann_bench/grouped_matmul.py
e7fa5373a9cdada2f97fe8a001ee51fbf4cc232c601d724412ba695a2ea1c585  cann_bench/grouped_matmul_swiglu_quant.py
e8dc0b56445a39af943f1b95fa9438c8661e871a03f448e0555a28fd3365e184  cann_bench/image_resize_normalize.py
8c33d246fc5f13456bb105a3cc306d69f96352c98db2c4a6252d47b14d46e9a2  cann_bench/kimi_delta_attention.py
0d968ff874f00df5d1712b3d6dda07c54cb6690e8c432fddcc1a019fdebb56bd  cann_bench/kv_cache_append.py
8f81962e640fa4d5ef75bd80310f40e079e2f576c618ab69478c1c7c006e254b  cann_bench/lact_ttt_chunk.py
e964ea57669ff99457ff0d5c04836e920e7c74e7ac529a4548e46768c838503d  cann_bench/linear_cross_entropy.py
887da6df2d4f5f66861b2b04af7b9bda1e1f4957cc5b2321d58d381205614096  cann_bench/lstm.py
c9c045f8048d8065fc56c6954c82f58ff66a6556a0cfc495d4d76648115c7484  cann_bench/mhc_post_grad.py
0820d0de1eb43bd33c8b0fd3776023e890c6545e8d755cbb9aa7a82174f8b626  cann_bench/mhc_sinkhorn.py
56dbab5eacff158b35c445512ab4933a04f8d6242282be277129cb6befd014f8  cann_bench/mla.py
6da9dae93b1826cc483b4b0c1a864e5976b45c1e543a94d7667d376851fa2ac1  cann_bench/mla_prolog.py
1d0728650754f4b4e698a64d418649dac31ee0040ede0fd044edece85c5e772b  cann_bench/moe_gating_top_k_softmax.py
95ca94f4839e964b6c65c885b3d4d776fdd8fc60c5ac8f24ef7cb2b972371f4f  cann_bench/moe_re_routing.py
14bf7d2b764f8849549c6dac235270d3e9f03f24cbc29f2b6c16279363ecea77  cann_bench/nms.py
2ec4dd688d7e72a6a65edac56a3b42144660463fb1d45986065a73c5018c9aa3  cann_bench/q4_0_dequant_matmul.py
66a1b79e38cd11b003a347d4f002b8dabb7bffc8fcbd1009491d2f31fca3ad54  cann_bench/quant_matmul.py
bc5d71eb78c49621258a8b5d33486e9f1500535b2e7ecc8e15481f30e483a429  cann_bench/rms_norm.py
46d092ffbf42cebed70d0b9f791f205734a6a77d11a551baf640f3ee4f39fcfd  cann_bench/roi_align.py
b750894928502366b139ee9ca06641eb83bd55cc2e6d5c0ef317a26113897371  cann_bench/scatter.py
83892007953b6a76c2bb1b074e63b13e252a6936b56ef220d29754720b8cdda0  cann_bench/scatter_block_update.py
f74f64437d9e3319706394737e120a731334445728834b26e93228d0bcf84a31  cann_bench/selective_scan.py
083b1b4a280ef5fb83a608b121611569bd4af1829c51c0983f39572d9e6400a5  cann_bench/softmax.py
fa3c2d83db0b14602199fc81c6fc8adea25586e80e683d704f5b74e852aa3ad6  cann_bench/sparse_flash_attention.py
f53047488f54611984d7b7b8cc85f4268875c8330a46564b29072bc439e778e8  cann_bench/sparse_lightning_indexer_grad_kl_loss_enhance.py
62f3b896ffc11de9b9e9cd0d67268966e29da9283040e274b19e9b47313a4cfb  cann_bench/strided_slice.py
7d7fceea067d675ece178f4973edf3b3304127752ab1e5d96955dff4dd47ce75  cann_bench/swi_glu.py
ef1ca4cee4a20aeac26951260453e35c00c4e73dbe15fb111b931900965a2ac6  cann_bench/tensor_program_vm.py
cf7244dd4a53e01654fa57fa449a5054c44408afdb459269353b81b011f95f4c  cann_bench/top_k.py
9bfa05791be70e6021495102febcbdbe2d9e15741aef3e9356f53235b5bc7dca  cann_bench/transpose.py
c70f0409c637917d466e5e30043325e457c3294fe2ee90788d1db0130c6270a9  cann_bench/unique.py
42e5c7ce7ebcf07a414c836c2116e2ca2659212274d79eeb34d32b2bfa355271  cann_bench/unsorted_segment_sum.py
10ba3bae8a9577d0793c1b8849b57a7ed4514048854b825b0c0807cb3a628e89  cann_bench/weight_quant_batch_matmul.py
302626435bb9240a554d8cf1a2ba4f0696566daf9385940c43d207b609621a7b  tests/test_exp.py
dbbb55bdff6675769d017696e8d040bb7648654f93ad9ca3a59c18647886ddaf  tests/test_r1_a.py
95268aabc936c32f6ae9a1b042567df5ebc685348d6808279d1da0ed0423b3f7  tests/test_r1_b.py
e31789574be4c607b58d749994a27fd8eb0f01ae666a36db96fcf4533261e5ec  tests/test_r2_a.py
6325de98f642732b2b0533da2cae531306cff3958760c5898b6ec6fe57175fe8  tests/test_r2_b.py
```
