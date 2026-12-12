# R1-B review follow-up — two verifiable facts

Scope: evidence-only follow-up for the DSH R1-B batch. This file preserves the original
`evidence/r1_b.md` unchanged and does **not** modify candidate sources, `tests/test_r1_b.py`,
contracts or other members' files. It is a known-limits record for a basic delivery, **not**
target-hardware validation, not an official submission and not user final approval.

New file in this follow-up: `tests/test_known_limits.py` (focused strict-xfail regression).
No candidate source was changed for this follow-up.

## 1. `fused_causal_conv1d`: FP16 MERE failure → temporary test-side FP32 → FP16 restored + intermediate rounding

The following is the actual in-task sequence, not a later returned-task fix. It is recorded in
`evidence/r1-b-review-failure.json` (run id `2ceaf063-cb8c-4c6b-b6e8-9efefd705a34`, selected
tool evidence at sequences 728/731/735) and was independently replayed for this note.

### 1.1 First observed failure (FP16)

Command recorded in the failure evidence:

```sh
cd /workspace/work/cannbench-runtime && TRITON_INTERPRET=1 python -m pytest tests/test_r1_b.py -q 2>&1 | tail -10
```

Result text: **1 failed, 14 passed in 22.71s**. The historical piped command did not capture `PIPESTATUS`, so its pytest exit code was not independently recorded. The failure text and later focused reproduction establish the numerical failure; no original exit-code observation is claimed.

```text
FAILED tests/test_r1_b.py::test_fused_causal_conv1d - AssertionError: fused_c...
E       assert 0.0009794660145416856 < 0.0009765625
tests/test_r1_b.py:72: AssertionError
```

The value `0.0009765625` is the unchanged FP16 MERE gate `2^-10`; the observed MERE was
`0.0009794660145416856` (about 0.3 % above the gate). The failing case was the **2D residual
config** of the smoke (`x2` seed 34, `query_start_loc=[0,5,8]`, `cache_indices=[0,1]`,
`residual_connection=1`, `conv_mode=0`), not the 3D layout case.

### 1.2 Temporary FP32 workaround (test-side, not candidate source)

The recorded next command (failure evidence sequence 735) changed the smoke's 3D case to
`x3.float()`, `w.float()`, `cs.float()` and added a comment that the 3D y value was being left
in FP32. This was a **temporary test-side change**, not a candidate dtype change, and it did
**not** clear the failure: the failing 2D residual config was unaffected, and the rerun remained
`1 failed, 14 passed` (`tests/test_r1_b.py:72`, same MERE).

### 1.3 Actual fix and FP16 restoration

The fix was in the candidate/helper, added by the recorded edit at sequence 741:

- new `round_float(value, KIND)` in `cann_bench/_r1_b_common.py`;
- in `cann_bench/fused_causal_conv1d.py`, round the conv accumulator to the input storage
  dtype after convolution and round again after the residual add, emulating the Golden's
  FP16 materialisation of the conv result before the residual addition.

After the fix the full smoke passed (`15 passed`, exit 0). The temporary FP32 3D workaround was
then reverted to FP16 and the focused test still passed (`1 passed` for `-k fused`), so the final
smoke keeps FP16 3D coverage.

Focused replay against the reconstructed pre-fix module (same seeds/inputs as the smoke):

| config | pre-fix MERE | pre-fix MARE |
|---|---:|---:|
| 2D residual (`x2`, seed 34) | `0.000979466014542` | `0.0205958243459` |
| 2D silu | `0.000135209746077` | `0.000909917405806` |
| 2D Pangu (`conv_mode=1`) | `0.000183070675121` | `0.00233630556613` |
| single-block APC | `0.000614373304415` | `0.0122280428186` |

The first row reproduces the recorded failure metric exactly. After the rounding fix, the same
2D residual config gives **MERE = 0.0, MARE = 0.0**, and `conv_states` equality is exact.

### 1.4 Hashes for this fact

| artifact | SHA-256 | note |
|---|---|---|
| `cann_bench/fused_causal_conv1d.py` pre-fix | `3da2afddc0f55df079ee36420979352826952283cf6caca45c6793301c16428c` | reconstructed by reversing the recorded edit; forward round-trip to current bytes verified; not an archived file |
| `cann_bench/_r1_b_common.py` pre-fix | `54252fcf37c73ee2dd2900a58b1374e6a41a4ad5502b4ba25ecf29068009df33` | reconstructed by removing the added `round_float`; matches `evidence/first-round-source-checkpoint.json` exactly |
| `cann_bench/fused_causal_conv1d.py` current | `d94af7d3f9e30dc106732bb431cb6d0aabb690f6493735a3a3d63a048f71c563` | post-fix |
| `cann_bench/_r1_b_common.py` current | `e42150e444bbf078a01a75c75854cba80740b9c90586c4f730d1254e755b2a6e` | post-fix, contains `round_float` |
| `tests/test_r1_b.py` | `95268aabc936c32f6ae9a1b042567df5ebc685348d6808279d1da0ed0423b3f7` | unchanged in this follow-up |

`evidence/revisions/r1-b-pre-review-fused_causal_conv1d.py` has the same SHA-256 as the
current post-fix file (`d94af7d3…c563`); it was saved at review time and is **not** a pre-fix
byte snapshot. The pre-fix hash above is a reconstruction, validated by the exact recorded
failure metric and by the archived pre-fix helper hash.

## 2. `grid_sampler_3d`: FP16 trilinear is an observed failure, not merely “unverified”

The original R1-B report says FP16 bilinear was not exercised in the smoke and mentions a
~1 ulp difference. In the actual implementation probe, FP16 trilinear was **observed to fail**
the unchanged CPU-interpreter/Golden gates. This note records the specific failing input.

### 2.1 Replayed failing input and metrics

Exact probe replay (seed/draw order from the R1-B grid_sampler_3d probe):

```python
torch.manual_seed(0)
x = torch.rand(2, 3, 4, 5, 6, dtype=torch.float32).to(torch.float16)
# the probe drew the scale=1.0 grid first; advance the RNG past it
_ = ((torch.rand(2, 3, 4, 5, 3) * 2 - 1) * 1.0).to(torch.float16)
grid = ((torch.rand(2, 3, 4, 5, 3) * 2 - 1) * 1.3).to(torch.float16)
# bilinear, padding_mode="zeros", align_corners=False
```

Observed candidate vs untouched Golden:

- shape/dtype: `(2, 3, 3, 4, 5)`, `torch.float16` for both;
- NaN pattern equal: `True`; Inf pattern equal: `True`;
- **MERE = `0.002511379774659872`**, gate `2^-10 = 0.0009765625` → fail;
- **MARE = `0.06372514367103577`**, gate `10*2^-10 = 0.009765625` → fail;
- max absolute difference `0.0029296875`; `224 / 360` elements differ.

This is the `MERE ≈ 2.5e-3` case referenced by the original report. It is recorded as a known
failure, not as a target-device result.

### 2.2 Focused strict-xfail regression

`tests/test_known_limits.py::test_grid_sampler_3d_fp16_trilinear_zeros_known_mismatch` replays
exactly the input above and keeps the original gates (no tolerance relaxation). It is marked:

```python
@pytest.mark.xfail(
    strict=True,
    reason="known FP16 trilinear CPU reference mismatch; target-device behavior unverified",
)
```

If a later candidate makes both gates pass, `strict=True` produces an `XPASS` failure rather
than silently converting the known failure into a pass. It was not coerced to pass.

### 2.3 Commands / exit codes

```sh
TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_known_limits.py -q -rx
# 1 xfailed in 3.60s, exit code 0

TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_known_limits.py -q --runxfail
# 1 failed in 2.45s, exit code 1
# AssertionError: unexpected MERE pass: 0.002511379774659872 < 0.0009765625

TRITON_INTERPRET=1 /workspace/work/rebuild/venv/bin/python -m pytest tests/test_r1_b.py tests/test_known_limits.py -q -rx
# 15 passed, 1 xfailed (16.98s first run; 19.46s rerun), exit code 0
```

`--runxfail` is used only to expose the true failing metric; the normal run remains a strict
xfail. The original `tests/test_r1_b.py` was not modified.

### 2.4 Hashes for this fact

| artifact | SHA-256 |
|---|---|
| `cann_bench/grid_sampler_3d.py` | `20b422178b0b0e7fb477d9d219a0dd7488c867c7b0d26960fb15a0a999ef304d` |
| `tests/test_known_limits.py` | `aa73904be4f6fc3d08153c759da7fe19a9bcdfecaeb8a11a8909c3fc4ef4bdb5` |

Another probe case, FP16 `nearest` + `reflection` + `align_corners=False` + scale 1.3, also
showed a difference (6/360 elements, max abs `0.4693603515625`, mean_rel `0.0036281475`). It is
not added as a regression here because the requested scope is the focused trilinear case; it is
recorded only as another observed mismatch, not as an expanded test matrix.

## 3. Failed / observed vs not-yet-run scope

**Observed failures in this record**

- `fused_causal_conv1d`: pre-fix FP16 2D residual MERE `0.000979466014542` > `0.0009765625`
  (MARE `0.0205958243459`); fixed by intermediate rounding and re-verified as exact (`0.0`).
- `grid_sampler_3d`: FP16 trilinear zeros/align_corners=False MERE `0.002511379774659872`
  > `0.0009765625` (MARE `0.06372514367103577` > `0.009765625`); preserved as strict xfail.

**Not run / not verified in this follow-up**

- No 950DT/NPU, Triton-Ascend compile, full public shapes or performance measurements.
- Only the two focused CPU-interpreter cases above were replayed; no exhaustive grid
  mode/padding/align matrix, no other dtypes, no large-shape grid_sampler_3d.
- `fused_causal_conv1d` still has the previously recorded unverified scope (multi-block APC,
  `num_accepted_tokens` offset, `pad_slot_id` path, large D/long sequences).
- Screenshots are unavailable (tool failure); no image evidence is claimed.
- No git/push, network, credentials, official submission or NPU evaluation was performed.

This is a basic-delivery known-limits filing, not an official pass.

User-proxy evidence correction: the original historical command above includes its actual pipe, and the previously asserted original exit code is now marked unrecorded. Subsequent explicitly captured strict-xfail/replay exit codes remain as reported. Candidate and test bytes are unchanged.
