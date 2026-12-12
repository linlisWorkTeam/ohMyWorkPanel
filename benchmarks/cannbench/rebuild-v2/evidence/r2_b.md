# R2-B 实现与验证

14 道题均已落盘，候选的张量计算由 Triton 内核执行。KV cache 按公开 README 和 `inplace_of` 约定更新并返回两个输入的原别名，Golden 使用副本计算数值预期。Flash Attention 梯度按 schema 返回输入 dtype，测试将未修改的 CPU FP64 Golden 结果转换为该 dtype 再比较。Lightning 的确定性路径固定遍历顺序，非确定性路径使用原子累加。

## CPU Triton 解释器

```bash
TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r2_b.py -q
```

退出码 **1**，**18 passed, 1 failed, 1 warning in 20.03s**。Triton 3.6.0，固定种子 7，张量计算用例为 FP32 或标明的 FP64，索引用 int32/int64。LSTM 警告来自 Golden 的 CPU 投影回退。

| 算子 | 冒烟规模与覆盖 | 结果 |
| --- | --- | --- |
| apply_rotary_pos_emb | B=1，S=3，Q/K heads=2/1，D=4。两种布局和旋转模式，跨步输入及 NaN | 2 通过 |
| kv_cache_append | 2 blocks × 2 slots，H=3，D=2，T=3。非连续 K、重复 slot、输出别名、无效 slot 和失败前后状态 | 通过 |
| attention_residual | v=[3,1,2,4]，alpha=0.4 | 通过 |
| flash_attention_score_grad_enhance | TND Q/K=3/4、heads=2/1、QK/V/rope 宽度=3/2/2，两个变长段带 PSE。BSND B=2、Q/K=2/3、宽度=2，带显式 mask 和 padding | 2 通过 |
| gqa | B=1，S/SK=2/3，heads=4/2，D=4，右下因果 | 通过 |
| lstm | B=1，S=3，input=2，hidden=3，proj=1。两层双向、batchFirst、初态和 bias、推理 dropout | 通过 |
| mla | BNSD，S/SK=2/3，heads=4/2，nope/rope=3/2，右下因果 | 通过 |
| mla_prolog | token=[1,2,5]，heads=2，latent Q/KV=3/3，rope=4。四个输出 | 通过 |
| selective_scan | u=[1,3,2]，状态宽度 3 | 通过 |
| sparse_flash_attention | B=1，S/SK=2/3，heads=2/1，D=64，topK=1，全掩码行 | 通过 |
| compressed_sparse_attention_core | B=1，S=3，heads=2，D=4，query_start=1，单压缩块及负索引 | 通过 |
| kimi_delta_attention | B=1，T=3，heads=2，Dk/Dv=3/2。归一化、初态和末态 | 通过 |
| lact_ttt_chunk | B=1，L=3，heads=1，D/Dh=2/3，chunk_size=2，含残缺末块。FP32 apply-first 无 Muon 和 FP64 update-first 有 Muon 通过 | 2 通过，FP32 update-first 有 Muon 失败 |
| sparse_lightning_indexer_grad_kl_loss_enhance | TND Q/K=3/3，目标/indexer heads=2，KV heads=1，目标/indexer 宽度=3/2，topK=3。重复索引、全空行、因果，固定顺序和原子累加 | 2 通过 |

LaCT 失败位置为最终 `w1[0,0,2,0]`。绝对误差 `1.1352123692631721e-05`，相对误差约 `3.05e-3`。原冒烟断言保留 `rtol=3e-5, atol=3e-6`。诊断运行如下，退出码 **0**，用与冒烟相同的种子、维度和两段。该脚本输出误差，退出码仅代表诊断完成。

```bash
TRITON_INTERPRET=1 PYTHONPATH=/workspace/work/cannbench-runtime /workspace/work/rebuild/venv/bin/python /tmp/r2_b_muon_probe.py
```

同一 FP32 输入下四个输出的绝对误差最大值依次为 `5.54e-6, 1.14e-5, 4.56e-6, 5.60e-6`，最大 MERE 和 MARE 分别为 `5.14e-4` 和 `3.05e-3`。同形 FP64 分支的最大绝对误差约 `7.33e-15`。公开 LaCT README 记载 FP32 Muon 对舍入扰动敏感，并为 MERE/MARE 指定独立阈值。此次仅计算小形状诊断指标，官方 checker 和完整 FP32 Muon 用例待验证。

## 未验证范围

- 完整公开形状、FP16/BF16、Triton-Ascend 编译和 950DT 性能及数值待验证。Flash 梯度的原子累加路径与 Lightning 固定顺序路径均待目标后端验证。
- Flash 的 TND sink 与 sparse modes 2/4、Lightning 的 BSND padding、LSTM 的无 projection 路径及其余可选组合未执行。LSTM 的 `bias=True` 且缺任一 bias 列表会显式报错，Golden 在这种情况下保留随机初始化的 bias。公开用例的 `bias=True` 均提供两个列表。
- KV 专门验证了 H/D 非连续布局和重复 slot。前两维无法用视图合并的 cache 上，候选仍按原始 strides 原地写入，Golden 的 clone/reshape 有可能写到临时副本。此类布局的 Golden 互操作待复核。
- 群聊和运行截图缺失。DSH 交叉复核、用户终审待完成。

## 源码 SHA-256

以下哈希对应上述最终测试版本，包含四个本批 helper 和测试入口。

```text
eaaa4c959f564b590978f10cd937b63128022a42ff7b4b3434b4af658bf16824  cann_bench/apply_rotary_pos_emb.py
0d968ff874f00df5d1712b3d6dda07c54cb6690e8c432fddcc1a019fdebb56bd  cann_bench/kv_cache_append.py
ae5af81071b8ac6f21b4ceb8ff6065414b495c29008aef23c69e4e80f35abecf  cann_bench/attention_residual.py
a1811af529c8c8c11b09263bee0181353d4776a7ea571986f9488fe179f7c4e6  cann_bench/flash_attention_score_grad_enhance.py
9324d02bbc0bed73f7f9a9e2170160fa4bac44476f6d58e54c312963943d5b22  cann_bench/gqa.py
887da6df2d4f5f66861b2b04af7b9bda1e1f4957cc5b2321d58d381205614096  cann_bench/lstm.py
56dbab5eacff158b35c445512ab4933a04f8d6242282be277129cb6befd014f8  cann_bench/mla.py
6da9dae93b1826cc483b4b0c1a864e5976b45c1e543a94d7667d376851fa2ac1  cann_bench/mla_prolog.py
f74f64437d9e3319706394737e120a731334445728834b26e93228d0bcf84a31  cann_bench/selective_scan.py
fa3c2d83db0b14602199fc81c6fc8adea25586e80e683d704f5b74e852aa3ad6  cann_bench/sparse_flash_attention.py
8d833e43b864ac8d6175f5cbe4cb2744436cdb2e220e98e421fc5fbe97a3d666  cann_bench/compressed_sparse_attention_core.py
8c33d246fc5f13456bb105a3cc306d69f96352c98db2c4a6252d47b14d46e9a2  cann_bench/kimi_delta_attention.py
8f81962e640fa4d5ef75bd80310f40e079e2f576c618ab69478c1c7c006e254b  cann_bench/lact_ttt_chunk.py
f53047488f54611984d7b7b8cc85f4268875c8330a46564b29072bc439e778e8  cann_bench/sparse_lightning_indexer_grad_kl_loss_enhance.py
2489c9cde80ab36ed1f1c525eb7ced366fb8f06dd72c75e3e7b53d75845835ff  cann_bench/_r2_b_attention.py
0c98df4986261331ffbc20f4ea26fb9ace8175adff0b57e93b9d35622fa86aa6  cann_bench/_r2_b_buffers.py
b3c8fb4bc44ab2988e267287a63f99fea937ab97600032a583e4d1683b77ea2d  cann_bench/_r2_b_matrix.py
a109938bcf7dbc1da1437a806d94b18ae68d6c565a431c20b3d3fd6ceb84ff77  cann_bench/_r2_b_validation.py
9b44b94269c680879065fe2dd1e10a2f29c8c26bfdb6e49887cdc30c9e275582  tests/test_r2_b.py
```
