"""CPU Triton-interpreter smoke tests for the OpenCode R1-A candidate batch.

Each test builds a tiny hand-crafted input, runs the untouched task Golden and
the candidate under TRITON_INTERPRET=1, and compares with the ecosystem
thresholds (MERE/MARE).  These are reduced-shape correctness smokes only: they
are not 950DT/NPU results and carry no performance conclusions.
"""

import importlib
import importlib.util
from pathlib import Path

import pytest
import torch

# Import the submodules directly; root-package re-exports may shadow these names.
arg_max_mod = importlib.import_module("cann_bench.arg_max")
cross_entropy_loss_mod = importlib.import_module("cann_bench.cross_entropy_loss")
cummin_mod = importlib.import_module("cann_bench.cummin")
gather_mod = importlib.import_module("cann_bench.gather")
gcd_mod = importlib.import_module("cann_bench.gcd")
linear_cross_entropy_mod = importlib.import_module("cann_bench.linear_cross_entropy")
rms_norm_mod = importlib.import_module("cann_bench.rms_norm")
scatter_mod = importlib.import_module("cann_bench.scatter")
softmax_mod = importlib.import_module("cann_bench.softmax")
strided_slice_mod = importlib.import_module("cann_bench.strided_slice")
swi_glu_mod = importlib.import_module("cann_bench.swi_glu")
top_k_mod = importlib.import_module("cann_bench.top_k")
transpose_mod = importlib.import_module("cann_bench.transpose")
unsorted_segment_sum_mod = importlib.import_module("cann_bench.unsorted_segment_sum")
unique_mod = importlib.import_module("cann_bench.unique")

ROOT = Path(__file__).resolve().parents[1]

THRESHOLDS = {
    torch.float16: 2.0**-10,
    torch.bfloat16: 2.0**-7,
    torch.float32: 2.0**-13,
}


def _golden(task):
    path = ROOT / "tasks" / task / "golden.py"
    spec = importlib.util.spec_from_file_location(f"r1a_golden_{task.replace('/', '_')}", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _rand(shape, dtype, seed=0, low=-1.0, high=1.0):
    g = torch.Generator().manual_seed(seed)
    return (torch.rand(shape, generator=g, dtype=torch.float32) * (high - low) + low).to(dtype)


def assert_matches(actual, expected, name=""):
    assert isinstance(actual, torch.Tensor), name
    assert actual.dtype == expected.dtype, f"{name}: dtype {actual.dtype} != {expected.dtype}"
    assert actual.shape == expected.shape, f"{name}: shape {actual.shape} != {expected.shape}"
    assert actual.device == expected.device, name
    if not expected.is_floating_point():
        assert torch.equal(actual, expected), f"{name}: values differ"
        return

    got = actual.detach().to(torch.float32).reshape(-1)
    want = expected.detach().to(torch.float32).reshape(-1)
    assert torch.equal(torch.isnan(got), torch.isnan(want)), f"{name}: NaN pattern"
    assert torch.equal(torch.isinf(got), torch.isinf(want)), f"{name}: Inf pattern"
    finite = torch.isfinite(got) & torch.isfinite(want)
    if not finite.any():
        return
    rel = (got[finite] - want[finite]).abs() / (want[finite].abs() + 1e-7)
    thr = THRESHOLDS[actual.dtype]
    assert rel.mean().item() < thr, f"{name}: MERE {rel.mean().item()} >= {thr}"
    assert rel.max().item() < 10.0 * thr, f"{name}: MARE {rel.max().item()} >= {10 * thr}"


def test_swi_glu():
    g = _golden("level1/swi_glu")
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = _rand((2, 4), dtype, seed=1)
        for dim in (-1, 1):
            assert_matches(swi_glu_mod.swi_glu(x, dim), g.swi_glu(x, dim), f"swi_glu/{dtype}/{dim}")
    x = _rand((3, 6), torch.float32, seed=2).transpose(0, 1)
    assert_matches(swi_glu_mod.swi_glu(x, 0), g.swi_glu(x, 0), "swi_glu/noncontig")


def test_arg_max():
    g = _golden("level2/arg_max")
    for dtype in (torch.float16, torch.float32, torch.int32):
        x = (torch.randn(3, 5) * 4).to(dtype)
        for dim in (0, -1):
            for keepdim in (False, True):
                assert_matches(
                    arg_max_mod.arg_max(x, dim, keepdim),
                    g.arg_max(x, dim, keepdim),
                    f"arg_max/{dtype}/{dim}/{keepdim}",
                )
    for value in (2.5, float("nan")):
        for dtype in (torch.float16, torch.float32):
            scalar = torch.tensor(value, dtype=dtype)
            for dim in (0, -1):
                assert_matches(
                    arg_max_mod.arg_max(scalar, dim),
                    g.arg_max(scalar, dim),
                    f"arg_max/scalar/{value}/{dtype}/{dim}",
                )
    scalar = torch.tensor(1.0)
    for dim in (1, -2):
        with pytest.raises(IndexError):
            arg_max_mod.arg_max(scalar, dim)
        with pytest.raises(IndexError):
            g.arg_max(scalar, dim)


def test_cummin():
    g = _golden("level2/cummin")
    for dtype in (torch.float16, torch.float32, torch.int32):
        x = (torch.randn(3, 5) * 4).to(dtype)
        for dim in (0, -1):
            ev, ei = g.cummin(x, dim)
            gv, gi = cummin_mod.cummin(x, dim)
            assert_matches(gv, ev, f"cummin_values/{dtype}/{dim}")
            assert_matches(gi, ei, f"cummin_indices/{dtype}/{dim}")


def test_gather():
    g = _golden("level2/gather")
    for dtype in (torch.float16, torch.float32, torch.int32):
        x = _rand((4, 5), dtype, seed=3)
        idx = torch.tensor([[0, 2, 4], [3, 1, 0]], dtype=torch.int64)
        assert_matches(gather_mod.gather(x, idx, 1), g.gather(x, idx, 1), f"gather/dim1/{dtype}")
        idx0 = torch.tensor([[0, 1, 2, 3, 0]] * 2, dtype=torch.int64)
        assert_matches(gather_mod.gather(x, idx0, 0), g.gather(x, idx0, 0), f"gather/dim0/{dtype}")


def test_gcd():
    g = _golden("level2/gcd")
    for dtype in (torch.int32, torch.int64):
        a = torch.tensor([[12, 0], [-18, 7]], dtype=dtype)
        b = torch.tensor([[8, 5], [24, 7]], dtype=dtype)
        assert_matches(gcd_mod.gcd(a, b), g.gcd(a, b), f"gcd/{dtype}")
    a = torch.tensor([[12], [-9], [0]], dtype=torch.int32)
    b = torch.tensor([[8, 15]], dtype=torch.int32)
    assert_matches(gcd_mod.gcd(a, b), g.gcd(a, b), "gcd/broadcast")


def test_rms_norm():
    g = _golden("level2/rms_norm")
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = _rand((2, 5), dtype, seed=4)
        gamma = _rand((5,), dtype, seed=5)
        assert_matches(rms_norm_mod.rms_norm(x, gamma), g.rms_norm(x, gamma), f"rms_norm/{dtype}")


def test_softmax():
    g = _golden("level2/softmax")
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = _rand((3, 6), dtype, seed=6, low=-4, high=4)
        for dim in (0, -1):
            assert_matches(softmax_mod.softmax(x, dim), g.softmax(x, dim), f"softmax/{dtype}/{dim}")
    for value in (2.5, float("nan"), float("inf"), float("-inf")):
        for dtype in (torch.float16, torch.bfloat16, torch.float32):
            scalar = torch.tensor(value, dtype=dtype)
            for dim in (0, -1):
                assert_matches(
                    softmax_mod.softmax(scalar, dim),
                    g.softmax(scalar, dim),
                    f"softmax/scalar/{value}/{dtype}/{dim}",
                )
    scalar = torch.tensor(1.0)
    for dim in (1, -2):
        with pytest.raises(IndexError):
            softmax_mod.softmax(scalar, dim)
        with pytest.raises(IndexError):
            g.softmax(scalar, dim)


def test_strided_slice():
    g = _golden("level3/strided_slice")
    x = _rand((4, 5, 6), torch.float32, seed=7)
    cases = [
        ([1, 0, 2], [4, 5, 6], [1, 1, 2]),
        ([1, 1, 1], [4, 5, 6], [2, 1, 3]),
        ([0, 1, 0], [4, 5, 6], [1, 2, 1]),
    ]
    for begin, end, strides in cases:
        assert_matches(
            strided_slice_mod.strided_slice(x, begin, end, strides),
            g.strided_slice(x, begin, end, strides),
            f"strided_slice/{begin}/{end}/{strides}",
        )


def test_transpose():
    g = _golden("level3/transpose")
    x = _rand((2, 3, 4), torch.float32, seed=8)
    for perm in ([0, 1, 2], [2, 0, 1], [2, 1, 0]):
        assert_matches(transpose_mod.transpose(x, perm), g.transpose(x, perm), f"transpose/{perm}")


def test_cross_entropy_loss():
    g = _golden("level2/cross_entropy_loss")
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = (_rand((3, 4, 2), dtype, seed=9, low=-3, high=3))
        t = torch.randint(0, 4, (3, 2), dtype=torch.int64)
        for red in ("mean", "sum", "none"):
            assert_matches(
                cross_entropy_loss_mod.cross_entropy_loss(x, t, red, -100),
                g.cross_entropy_loss(x, t, red, -100),
                f"ce/{dtype}/{red}",
            )
    x = _rand((3, 4), torch.float32, seed=10)
    t = torch.tensor([0, 1, 2], dtype=torch.int64)
    t[0] = 3
    assert_matches(
        cross_entropy_loss_mod.cross_entropy_loss(x, t, "mean", 3),
        g.cross_entropy_loss(x, t, "mean", 3),
        "ce/ignore",
    )
    soft = torch.softmax(torch.randn(3, 4), dim=1)
    assert_matches(
        cross_entropy_loss_mod.cross_entropy_loss(x, soft, "mean", -100),
        g.cross_entropy_loss(x, soft, "mean", -100),
        "ce/soft",
    )


def test_scatter():
    g = _golden("level2/scatter")
    base = torch.tensor([10.0, 20.0, 30.0, 40.0])
    idx = torch.tensor([2, 0], dtype=torch.int64)
    upd = torch.tensor([1.0, 2.0])
    for red in (None, "add", "amin", "amax", "multiply"):
        assert_matches(
            scatter_mod.scatter(base, 0, idx, upd, red),
            g.scatter(base, 0, idx, upd, red),
            f"scatter/{red}",
        )

    data = _rand((4, 5), torch.float32, seed=11)
    sidx = torch.tensor([[0, 1, 2], [3, 4, 0], [1, 1, 2], [4, 3, 2]], dtype=torch.int64)
    supd = _rand((4, 3), torch.float32, seed=12)
    for red in (None, "add", "amin", "amax", "multiply"):
        assert_matches(
            scatter_mod.scatter(data, 1, sidx, supd, red),
            g.scatter(data, 1, sidx, supd, red),
            f"scatter2d/{red}",
        )

    d3 = torch.tensor([[10.0, 20.0], [30.0, 40.0], [50.0, 60.0]])
    i3 = torch.tensor([[0, 2], [2, 0]], dtype=torch.int32)
    u3 = torch.tensor([[1.0, 2.0], [3.0, 4.0]])
    for red in (None, "multiply"):
        assert_matches(
            scatter_mod.scatter(d3, 0, i3, u3, red),
            g.scatter(d3, 0, i3, u3, red),
            f"scatter3d/{red}",
        )


def test_unsorted_segment_sum():
    g = _golden("level2/unsorted_segment_sum")
    for dtype in (torch.float16, torch.bfloat16, torch.float32, torch.int32, torch.int64):
        data = _rand((6, 3), dtype, seed=13, low=-3, high=3)
        ids = torch.tensor([0, 2, 2, 1, 4, 0], dtype=torch.int32)
        assert_matches(
            unsorted_segment_sum_mod.unsorted_segment_sum(data, ids, 5),
            g.unsorted_segment_sum(data, ids, 5),
            f"uss/{dtype}",
        )
    data = _rand((4, 2, 2), torch.float32, seed=14)
    ids = torch.tensor([1, 0, 1, 0], dtype=torch.int64)
    assert_matches(
        unsorted_segment_sum_mod.unsorted_segment_sum(data, ids, 3),
        g.unsorted_segment_sum(data, ids, 3),
        "uss/extra-segments",
    )


def test_top_k():
    g = _golden("level3/top_k")
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = (_rand((3, 6), dtype, seed=15, low=-5, high=5))
        for k, dim, largest in ((2, -1, True), (3, 1, False), (2, 0, True)):
            ev, ei = g.top_k(x, k, dim, largest)
            gv, gi = top_k_mod.top_k(x, k, dim, largest)
            assert_matches(gv, ev, f"topk_values/{dtype}/{k}/{dim}/{largest}")
            assert torch.equal(gi.sort().values, ei.sort().values) or torch.equal(gi, ei), \
                f"topk_indices/{dtype}/{k}/{dim}/{largest}"
            gath = torch.gather(x, dim if dim >= 0 else dim + x.dim(), gi)
            assert torch.equal(gath, gv), f"topk gather/{dtype}/{k}/{dim}/{largest}"
    for dtype in (torch.int8, torch.uint8, torch.int32, torch.int64):
        x = torch.randint(0, 50, (2, 7)).to(dtype)
        ev, ei = g.top_k(x, 2, -1, True)
        gv, gi = top_k_mod.top_k(x, 2, -1, True)
        assert torch.equal(gv, ev), f"topk int values {dtype}"
        assert torch.unique(gi, dim=-1).shape == gi.shape, f"topk int distinct {dtype}"
        assert torch.equal(torch.gather(x, -1, gi), gv), f"topk int gather {dtype}"


def test_unique():
    g = _golden("level3/unique")
    for dtype in (torch.float16, torch.bfloat16, torch.float32, torch.int8, torch.int32,
                  torch.int64, torch.uint8):
        x = torch.tensor([[3, 1, 2, 1], [3, 5, 2, 7]]).to(dtype)
        ey = g.unique(x, return_inverse=False)
        assert torch.equal(unique_mod.unique(x, return_inverse=False), ey), f"unique/{dtype}"
        ey, ei = g.unique(x, return_inverse=True)
        gy, gi = unique_mod.unique(x, return_inverse=True)
        assert torch.equal(gy, ey), f"unique-inv-y/{dtype}"
        assert torch.equal(gi, ei), f"unique-inv-idx/{dtype}"
        assert torch.equal(gy[gi], x), f"unique reconstruct/{dtype}"


def test_linear_cross_entropy():
    g = _golden("level4/linear_cross_entropy")
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        hidden = _rand((4, 5), dtype, seed=16)
        weight = _rand((6, 5), dtype, seed=17, low=-0.02, high=0.02)
        labels = torch.tensor([0, 5, 2, 3], dtype=torch.int32)
        for red in ("mean", "sum"):
            assert_matches(
                linear_cross_entropy_mod.linear_cross_entropy(hidden, weight, labels, red, -100),
                g.linear_cross_entropy(hidden, weight, labels, red, -100),
                f"lce/{dtype}/{red}",
            )
    hidden = _rand((3, 4), torch.float32, seed=18)
    weight = _rand((5, 4), torch.float32, seed=19, low=-0.02, high=0.02)
    labels = torch.tensor([1, 0, 4], dtype=torch.int32)
    labels[0] = 0
    assert_matches(
        linear_cross_entropy_mod.linear_cross_entropy(hidden, weight, labels, "mean", 0),
        g.linear_cross_entropy(hidden, weight, labels, "mean", 0),
        "lce/ignore",
    )
