# R1-A revision: rank-zero arg_max / softmax

Scope: only the rank-zero branches of `cann_bench/arg_max.py` and
`cann_bench/softmax.py`, plus focused scalar tests in `tests/test_r1_a.py`.
No other operator, performance work, or contract change. `evidence/r1_a.md`
is kept unchanged as the prior report.

## What changed

- `arg_max.py`: rank-zero inputs now validate `dim` (only `0`/`-1` accepted,
  others raise `IndexError`) and allocate the int64 output with
  `torch.empty((), ...)`. A real Triton kernel `_scalar_index_kernel` stores
  index `0`; no `torch.zeros` result path remains.
- `softmax.py`: rank-zero inputs validate `dim` the same way, allocate with
  `torch.empty((), ...)`, and a real Triton kernel `_scalar_softmax_kernel`
  reads the scalar and writes `1.0` for finite values, `NaN` for `NaN` and
  `±Inf`, preserving input dtype.
- `tests/test_r1_a.py`: added focused scalar Golden regressions for finite and
  `NaN` (arg_max), and finite / `NaN` / `±Inf` (softmax), covering both `dim=0`
  and `dim=-1`, dtype/shape, and rejection of other dims.
- Test module imports were switched from `import cann_bench.X as X_mod` to
  `importlib.import_module("cann_bench.X")` because the shared root
  `cann_bench/__init__.py` (integration, not edited here) re-exports the
  operator functions and shadowed submodule attribute access. This is test
  plumbing only; operator code is unchanged by it.

## Exact commands and results

```bash
cd /workspace/work/cannbench-runtime
TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r1_a.py -q
# 15 passed in 11.87s, exit 0 (repeated: 15 passed in 11.38s, exit 0)

TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r1_a.py -q -k "arg_max or softmax"
# 2 passed, 13 deselected, exit 0

/workspace/work/rebuild/venv/bin/python tools/audit_candidates.py
# JSON report, "missing": [], "errors": [], exit 0
```

CPU Triton interpreter only (Triton 3.6.0). These are not 950DT/NPU results and
carry no performance conclusion.

## Source SHA-256 (after revision)

```text
8f3861d48f708841550c14c7bbf56fc8e41e20f9da00b83a95c3b0fb7644163d  cann_bench/arg_max.py
083b1b4a280ef5fb83a608b121611569bd4af1829c51c0983f39572d9e6400a5  cann_bench/softmax.py
dbbb55bdff6675769d017696e8d040bb7648654f93ad9ca3a59c18647886ddaf  tests/test_r1_a.py
```

## Residual risk

- Only reduced-shape interpreter smokes; no NPU/950DT validation.
- Scalar tests cover finite/NaN/±Inf and dim rejection as requested, not the
  full 0-8 dimension support matrix.
- R1-B, R2-A, R2-B operator sources were not modified by this task.
