# Exp administrator first review

Exported verbatim from the completed native Codex review message by the guide. Codex could not write the requested report in its read-only sandbox.

**Exp 技术首审结论：退回 OpenCode 修订，复测通过后再纳入 v1 演示。** 当前源码 SHA-256 为 `10677e2a9b4a7f7e746ea165c34404dd63ef18074aedf41409c1516c2aee8e9f`，与指导者的 CUDA sm80 离线编译失败记录一致。

1. **修复 JIT 编译错误。** 将内核引用的 `_KIND_FP16`、`_KIND_BF16` 改为真正的 `tl.constexpr` 或字面量。禁止启用 `TRITON_ALLOW_NON_CONSTEXPR_GLOBALS`。
2. **显式关闭浮点融合。** 在内核启动和离线编译探针中都设置 `enable_fp_fusion=False`。让探针以运行时参数传入 `scale` 和 `shift`，检查生成代码，确认乘法和加法分别舍入。源码分写两步仍可能被编译器融合。
3. **处理正底数转 FP32 后的边界。** 先按原始 `base > 0` 选择分支，再转 FP32。转成 `0` 时取 `log_base = -inf`，转成或正溢出至 `+inf` 时取 `log_base = +inf`。`math.log(0)` 会抛异常。本地探针观察到原生 `struct` 将 `1e40` 转为 `inf`，未复现 `OverflowError`。只需补一组聚焦回归，用 `base=1e-50` 和 `1e40`、FP32 输入 `[-1, 0, 1]` 对照 Golden。

修订后复跑 CPU 解释器测试和离线编译探针，记录新源码 SHA-256、实际命令、退出码和输入规模。现有报告记录了 139 个 CPU 解释器测试通过，其中 20 个公开用例使用缩减形状。本次环境缺少 Torch，Golden 探针未运行。950DT 验证和用户终审仍待完成。

只读沙箱拒绝写入 `evidence/exp-admin-review.md`。以上为首审正文，候选源码和测试均未修改。
