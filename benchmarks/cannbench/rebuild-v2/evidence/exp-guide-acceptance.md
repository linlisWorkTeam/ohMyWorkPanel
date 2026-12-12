# Exp stage acceptance by the authorized user proxy

Accepted only as a basic local-demo candidate after the administrator rejection and OpenCode revision. The real user has not given final submission approval.

- Source SHA-256: `6ba8b68663e4f0d93414b79ff489859f3534a6fedf8f6814f6e9c2181095b8be`.
- Independent command: `TRITON_INTERPRET=1 python -m pytest tests/test_exp.py -q`; exit 0, 140 passed, 8 expected special-value warnings; CPU interpreter, reduced shapes.
- Offline command: `PYTHONPATH=. python tools/compile_exp_cuda.py`; exit 0, 6 CUDA sm80 variants compiled (fp16/bf16/fp32, natural/custom base), no `fma.rn.f32` found. No GPU execution and no Ascend compilation.
- Remaining: no full-shape/950DT validation or performance result; bf16 subnormal caveat remains.
- Screenshot capture is blocked by the desktop tool platform error `application network policy is unavailable`; no screenshot evidence exists for this stage.
