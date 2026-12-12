# Exp implementation evidence (rebuild-v2)

## Scope

Implemented only the `tasks/level1/exp` contract as `cann_bench.exp`. No public
contract, manifest, authentication, model configuration, or framework file was
modified.

Candidate tensor computation is performed in a Triton kernel. Torch is used only
for output allocation, tensor metadata, and test-reference generation. The
wrapper does not call `contiguous()`, `copy_()`, Torch math, or Torch dtype
conversion on tensor data.

## Files changed

| File | SHA-256 |
|---|---|
| `cann_bench/__init__.py` | `496e379eea3240e985e8d7b20526d2106e78be0f984c9cbfb559bd93c8dc1a1a` |
| `cann_bench/exp.py` | `10677e2a9b4a7f7e746ea165c34404dd63ef18074aedf41409c1516c2aee8e9f` |
| `tests/test_exp.py` | `0e5e321e97024caba8a876206b17b9cc46d3b7a961fdbccec7c4b81c9ae910c4` |
| `evidence/exp-implementation.md` | this file |

Untouched contract hashes (verified against `task-manifest.json`):

| Contract file | SHA-256 |
|---|---|
| `tasks/level1/exp/operator.json` | `2f1c8671a2d61cde57fc21833b47a5b11ec4afd5a578c949039f0d53de5e344b` |
| `tasks/level1/exp/cases.json` | `ab3fe510ea33664d73295cf5b5b351ec676127dea914367c8455cc882fa147f7` |
| `tasks/level1/exp/golden.py` | `3549ad7ddd315c58d6c4ab4a526ffd802c168ce61b4396a62aefc63aed1c27f3` |
| `tasks/level1/exp/README.md` | `ac76a9d0b711934727c0e0e66a0baf6d9d022cc12fe0de1c4b54c851a141c90c` |

## Commands and results

### Snapshot verification

```text
$ python tools/verify_snapshot.py
Verified: 60 operators, 1200 public cases, 240 SHA-256 file digests
EXIT:0
```

### Initial test run (kept for transparency)

```text
$ TRITON_INTERPRET=1 python -m pytest tests/test_exp.py -q
...
FAILED tests/test_exp.py::test_scaled_public_case[case12] - TypeError: uniform_(): argument 'from' (position 1) must be float, not NoneType
FAILED tests/test_exp.py::test_scaled_public_case[case13] - TypeError: uniform_(): argument 'from' (position 1) must be float, not NoneType
2 failed, 137 passed, 7 warnings in 4.64s
```

The two failures were in the test input generator, not in the candidate kernel:
public cases 12 and 13 encode special-value cases as `value_range: [null, null]`
rather than `null`. The generator now treats either representation as an
unbounded special-value case. No tolerance or candidate behavior was changed.

### Final test run

```text
$ TRITON_INTERPRET=1 python -m pytest tests/test_exp.py -q
139 passed, 7 warnings in 6.96s
EXIT:0
```

The 7 warnings are NumPy overflow/invalid-value warnings from the Triton
interpreter for intentionally overflowing/special-value inputs; they are not
test failures.

## Test coverage

`tests/test_exp.py` runs the candidate against the untouched Golden module via
`importlib` and compares NaN positions, Inf positions/signs, and the contract
relative-error metric (`MERE < threshold`, `MARE < 10 * threshold`).

Covered:

- Scaled representatives of all 20 public cases, with original and reduced
  shapes recorded below.
- All schema dtypes: `float16`, `bfloat16`, `float32`.
- Non-contiguous inputs: transpose, stepped slice, permute, and zero-stride
  expanded view.
- Rank-zero scalar, empty tensors `(0,)`, `(2,0,3)`, `(3,0)`, `(0,0)`.
- Attribute matrix: `base` in `{-5,-1,0,0.5,1,2,10,1024}`, `scale` in
  `{0,0.5,1,-2}`, `shift` in `{0,1,-3.5}`.
- `base=1` with finite, `NaN`, `+Inf`, `-Inf` inputs.
- Special values across all dtypes and `base` in `{-1,1,2}`.
- Cancellation-sensitive `scale`/`shift` pairs, including `2^x` and `10^x`.
- Unsupported dtype rejection for `float64`, `int32`, `int64`, `bool`,
  `complex64`.
- Fresh output allocation (no aliasing with the input).

### Original vs reduced shapes

Reduction caps per axis are `(3, 5, 7, 4, 2, 3, 2, 2)`; dimensions are reduced
deterministically to stay small on the CPU interpreter. These are scaled
representatives, not the full public shapes.

| Case | dtype | base / scale / shift | Original shape (elements) | Reduced shape (elements) |
|---|---|---|---|---|
| 1 | float16 | -1.0 / 1.0 / 0.0 | (1024, 1024) (1048576) | (3, 5) (15) |
| 2 | float32 | -1.0 / 1.5 / 0.0 | (2048, 2048) (4194304) | (3, 5) (15) |
| 3 | bfloat16 | -1.0 / 2.0 / 0.0 | (4096, 4096) (16777216) | (3, 5) (15) |
| 4 | float16 | -1.0 / 0.5 / 0.0 | (8192, 8192) (67108864) | (3, 5) (15) |
| 5 | float32 | -1.0 / 1.0 / 1.0 | (8192, 8192) (67108864) | (3, 5) (15) |
| 6 | bfloat16 | 2.0 / 1.0 / 0.0 | (1023, 1023) (1046529) | (3, 5) (15) |
| 7 | float16 | 2.0 / 1.5 / 0.0 | (1009, 1021) (1030189) | (3, 5) (15) |
| 8 | float32 | 10.0 / 1.0 / 0.0 | (1537, 769) (1181953) | (3, 5) (15) |
| 9 | bfloat16 | -1.0 / 2.0 / 0.5 | (363, 367, 373) (49691433) | (3, 5, 7) (105) |
| 10 | float16 | -1.0 / 1.0 / 2.0 | (2049, 513) (1051137) | (3, 5) (15) |
| 11 | float32 | 2.0 / 1.4 / 0.0 | (3, 7, 13, 4003) (1092819) | (3, 5, 7, 4) (420) |
| 12 | bfloat16 | -1.0 / 0.5 / 0.5 | (1000007,) (1000007) | (3,) (3) |
| 13 | float32 | 2.0 / 1.0 / 1.0 | (11, 13, 17, 67, 67) (10912759) | (3, 5, 7, 4, 2) (840) |
| 14 | float16 | -1.0 / 2.0 / 1.0 | (3, 7, 11, 13, 1013) (3042039) | (3, 5, 7, 4, 2) (840) |
| 15 | float32 | -1.0 / 1.0 / 0.5 | (512, 2049) (1049088) | (3, 5) (15) |
| 16 | bfloat16 | -1.0 / 1.2 / 0.0 | (255, 8193) (2089215) | (3, 5) (15) |
| 17 | float16 | 0.5 / 0.01 / 0.0 | (4097, 511) (2093567) | (3, 5) (15) |
| 18 | float32 | 2.0 / 0.5 / 0.0 | (2, 511, 2049) (2094078) | (2, 5, 7) (70) |
| 19 | bfloat16 | 10.0 / 0.5 / 0.5 | (4, 255, 2049) (2089980) | (3, 5, 7) (105) |
| 20 | float16 | 3.0 / 0.25 / -2.0 | (2, 3, 17, 1024, 101) (10549248) | (2, 3, 7, 4, 2) (336) |

## Numerical implementation notes

- `float16`/`bfloat16` values are loaded and promoted to `float32` inside the
  kernel, matching Golden's promoted compute dtype. `float32` stays `float32`.
- `base > 0`: `base` is rounded to `float32` before the logarithm, then the
  `float32` log is rounded to `float32`, matching
  `torch.log(torch.tensor(base, dtype=torch.float32))`. Verified equal for
  `0.5, 1, 2, 3, 10, 1024, 1.0001, 7.77`.
- `base <= 0`: natural exponential path; no logarithm is applied.
- `scale` and `shift` are rounded to `float32` and applied as two separate
  kernel operations, mirroring Golden's separate Torch `scale*x` then `+shift`
  and avoiding an explicitly fused multiply-add expression.
- Arbitrary strides, including zero strides, are handled inside the kernel via
  linear-index decomposition against the reversed shape/stride tuples. No
  Torch layout conversion is performed.
- Empty tensors return a correctly shaped/dtyped empty output without launching
  a kernel. Rank-zero tensors use the same kernel with no stride dimensions.
- `bfloat16` output uses an in-kernel round-to-nearest-even conversion before
  storing, so normal finite results match Golden's `.to(bfloat16)` rounding
  rather than the Triton interpreter's truncating cast.
- Unsupported dtypes raise `TypeError` explicitly.

## Honest gaps and risks

- This evidence is **CPU Triton interpreter only** (`TRITON_INTERPRET=1`). It is
  not a 950DT/NPU run and contains no performance measurements.
- The tests use reduced shapes; the full public shapes were not executed.
- Triton-Ascend compilation/execution was not exercised here. Kernel features
  used (static-range stride decomposition, `int64` offsets, `tl.exp`, bitcast
  rounding) are intended to be portable, but device support must still be
  validated on the target backend.
- The separate `scale` multiply and `shift` add are distinct Triton
  operations; a backend optimizer could still contract them into an FMA. The
  CPU interpreter does not model that codegen risk.
- The manual `bfloat16` RNE path is exact for normal finite values and
  non-finite values, but `float32` subnormal inputs (exponent field zero) may
  round differently from Golden; the absolute difference is below `1e-38`.
- No official submission, NPU evaluation, git operation, external HTTP request,
  or credential access was performed.
