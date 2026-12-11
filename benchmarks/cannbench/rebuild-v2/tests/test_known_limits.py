"""Known-limit regressions for R1-B candidates (CPU Triton interpreter).

These tests preserve an observed numerical limit; they are not target-hardware
approval.  The FP16 trilinear case below failed the unchanged ecosystem
MERE/MARE gates on the CPU interpreter, so it is recorded as a strict xfail
instead of being silently omitted or having its thresholds relaxed.
"""

import importlib
import importlib.util
from pathlib import Path

import pytest
import torch

ROOT = Path(__file__).resolve().parents[1]

# Ecosystem gates used by tests/test_r1_b.py, unchanged:
# fp16 MERE < 2^-10, MARE < 10 * 2^-10.
FP16_MERE = 2.0**-10
FP16_MARE = 10.0 * FP16_MERE


def _golden(task):
    path = ROOT / "tasks" / task / "golden.py"
    spec = importlib.util.spec_from_file_location(
        f"golden_{task.replace('/', '_')}", path
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.mark.xfail(
    strict=True,
    reason="known FP16 trilinear CPU reference mismatch; target-device behavior unverified",
)
def test_grid_sampler_3d_fp16_trilinear_zeros_known_mismatch():
    """Replay the observed FP16 trilinear failure with its original seed.

    Seed/shape/scale are the ones from the R1-B grid_sampler_3d probe:
    manual_seed(0), x [2,3,4,5,6] fp16, grid [2,3,4,5,3] fp16 scaled by 1.3,
    bilinear / zeros / align_corners=False.  The probe first drew the scale=1.0
    grid, so the scale=1.3 case uses the second grid draw; that draw is
    replayed here.  Measured MERE 2.511379775e-3 against the unchanged 2^-10
    gate (MARE 6.372514367e-2 against 10*2^-10).
    """
    g = _golden("level2/grid_sampler_3d")
    mod = importlib.import_module("cann_bench.grid_sampler_3d")

    torch.manual_seed(0)
    x = torch.rand(2, 3, 4, 5, 6, dtype=torch.float32).to(torch.float16)
    # The probe's scale=1.0 grid draw comes first; advance the RNG past it.
    _ = ((torch.rand(2, 3, 4, 5, 3) * 2 - 1) * 1.0).to(torch.float16)
    grid = ((torch.rand(2, 3, 4, 5, 3) * 2 - 1) * 1.3).to(torch.float16)

    expected = g.grid_sampler_3d(x, grid, "bilinear", "zeros", False)
    actual = mod.grid_sampler_3d(x, grid, "bilinear", "zeros", False)

    assert actual.dtype == expected.dtype
    assert actual.shape == expected.shape

    got = actual.detach().to(torch.float32).reshape(-1)
    want = expected.detach().to(torch.float32).reshape(-1)
    assert torch.equal(torch.isnan(got), torch.isnan(want))
    assert torch.equal(torch.isinf(got), torch.isinf(want))
    finite = torch.isfinite(got) & torch.isfinite(want)
    rel = (got[finite] - want[finite]).abs() / (want[finite].abs() + 1e-7)

    # Unchanged gates.  A future fix that makes both pass turns this strict
    # xfail into XPASS, which pytest reports as a failure rather than hiding.
    assert rel.mean().item() < FP16_MERE, (
        f"unexpected MERE pass: {rel.mean().item()} < {FP16_MERE}"
    )
    assert rel.max().item() < FP16_MARE, (
        f"unexpected MARE pass: {rel.max().item()} < {FP16_MARE}"
    )
