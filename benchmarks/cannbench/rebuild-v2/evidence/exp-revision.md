# Exp v1 revision evidence

## Scope

Quick v1 revision addressing the Codex administrator first-review blockers in
`evidence/exp-admin-review.md`. Only `cann_bench/exp.py` and the focused
regression test in `tests/test_exp.py` were changed. The prior implementation
report `evidence/exp-implementation.md` and the failed offline compile record
`evidence/exp-initial-offline-compile.json` were preserved unmodified.

No public contract, manifest, authentication, model configuration, framework,
or unrelated operator was touched. No git, network, credentials, NPU evaluation,
or official submission was performed.

## Files and new SHA-256

| File | SHA-256 |
|---|---|
| `cann_bench/exp.py` | `6ba8b68663e4f0d93414b79ff489859f3534a6fedf8f6814f6e9c2181095b8be` |
| `tests/test_exp.py` | `302626435bb9240a554d8cf1a2ba4f0696566daf9385940c43d207b609621a7b` |
| `cann_bench/__init__.py` (unchanged) | `496e379eea3240e985e8d7b20526d2106e78be0f984c9cbfb559bd93c8dc1a1a` |
| `evidence/exp-implementation.md` (preserved) | `1dd60c5eac70ebcc989420d921e015754a65ab76c256bf6442e60e055ecec0ab` |

Untouched contract hashes remain as recorded in `evidence/exp-implementation.md`
and were re-verified against `task-manifest.json` by `tools/verify_snapshot.py`.

## Blocking fixes

1. **JIT compile failure from ordinary `_KIND_*` globals.** The `@triton.jit`
   kernel no longer references module globals. The output-kind branch now uses
   literal comparisons (`if OUT_KIND == 0` for fp16, `elif OUT_KIND == 1` for
   bf16). `TRITON_ALLOW_NON_CONSTEXPR_GLOBALS` was not enabled. The module-level
   integer constants are still used only by the Python wrapper to select
   `out_kind`; they are not read inside the kernel body.

2. **Disable floating-point fusion.** The kernel is launched with
   `enable_fp_fusion=False`, so the separate scale multiply and shift add in
   `cann_bench/exp.py:58-59` cannot be contracted into an FMA. This is the only
   launch change; no general optimization was added.

3. **Base > 0 after float32 conversion.** The wrapper keeps the original
   `base > 0` branch, converts `base` to float32, and then handles the boundary:
   float32 result `0.0` maps to `log_base = -inf`; float32 `+inf` maps to
   `log_base = +inf`; otherwise the float32-rounded scalar log is used. Python
   `math.log(0)` is never called.

Focused regression test `test_base_fp32_zero_and_inf_boundary` uses fp32 input
`[-1, 0, 1]` with `base=1e-50` and `base=1e40` and compares against the
unchanged Golden. Observed values:

```text
base=1e-50  golden=[inf, nan, 0.0]  candidate=[inf, nan, 0.0]
base=1e+40  golden=[0.0, nan, inf]  candidate=[0.0, nan, inf]
```

This matches Golden's own `float32` base conversion (`torch.log(torch.tensor(base,
dtype=torch.float32))` underflowing `1e-50` to `0.0` and overflowing `1e40` to
`inf`), including the `0 * ±inf = NaN` term.

## Command and result

```text
$ TRITON_INTERPRET=1 python -m pytest tests/test_exp.py -q
140 passed, 9 warnings in 5.51s
EXIT:0
```

Test count increased from 139 to 140 by exactly the one focused boundary
regression. The warnings are Triton interpreter `overflow`/`invalid value`
`RuntimeWarning`s for intentionally inf/NaN-carrying inputs; not failures. The
reported warning count varies between runs (observed 8 and 9) because the
Python warnings filter de-duplicates repeated messages; the passed count and
exit code were stable across reruns. No tolerance was changed.

Snapshot re-verification:

```text
$ python tools/verify_snapshot.py
Verified: 60 operators, 1200 public cases, 240 SHA-256 file digests
EXIT:0
```

## Remaining limitations

- Evidence is **CPU Triton interpreter only** with reduced shapes; it is not a
  950DT/NPU result and contains no performance claim.
- Offline CUDA compilation and packaging are handled by the guide immediately
  after this task. This revision did not rerun the offline compile probe;
  blocker 1 is confirmed at source level (no ordinary globals inside the kernel)
  and blocker 2 by the `enable_fp_fusion=False` launch flag, but the definitive
  generated-code / no-FMA confirmation still requires the guide's compile probe.
- The full public shapes were not executed; the original vs reduced shape table
  in `evidence/exp-implementation.md` still applies.
- Triton-Ascend backend/hardware behavior was not exercised.
- The pre-existing bf16 float32-subnormal rounding caveat noted in
  `evidence/exp-implementation.md` is unchanged.
