import importlib.util
import json
from pathlib import Path

import pytest
import torch

import cann_bench

ROOT = Path(__file__).resolve().parents[1]
TASK_DIR = ROOT / "tasks" / "level1" / "exp"

DTYPES = {
    "float16": torch.float16,
    "bfloat16": torch.bfloat16,
    "float32": torch.float32,
}
THRESHOLDS = {
    torch.float16: 2.0**-10,
    torch.bfloat16: 2.0**-7,
    torch.float32: 2.0**-13,
}
_REDUCTION_CAPS = (3, 5, 7, 4, 2, 3, 2, 2)


def _load_golden():
    spec = importlib.util.spec_from_file_location("exp_golden", TASK_DIR / "golden.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.exp


golden_exp = _load_golden()
CASES = json.loads((TASK_DIR / "cases.json").read_text())


def reduced_shape(shape):
    return tuple(min(dim, _REDUCTION_CAPS[i % len(_REDUCTION_CAPS)]) for i, dim in enumerate(shape))


def _make_input(shape, dtype, value_range, note):
    if value_range is None or value_range[0] is None:
        count = 1
        for dim in shape:
            count *= dim
        flat = torch.linspace(-2.0, 2.0, count, dtype=torch.float32)
        if "inf" in note:
            flat[0] = float("inf")
            flat[1] = float("-inf")
        if "nan" in note:
            flat[0] = float("nan")
        return flat.reshape(shape).to(dtype)
    low, high = value_range
    return torch.empty(shape, dtype=torch.float32).uniform_(low, high).to(dtype)


def assert_matches(actual, expected):
    assert isinstance(actual, torch.Tensor)
    assert actual.dtype == expected.dtype
    assert actual.shape == expected.shape
    assert actual.device == expected.device

    got = actual.detach().to(torch.float32).reshape(-1)
    want = expected.detach().to(torch.float32).reshape(-1)

    assert torch.equal(torch.isnan(got), torch.isnan(want))
    assert torch.equal(torch.isinf(got), torch.isinf(want))
    inf_mask = torch.isinf(want)
    if inf_mask.any():
        assert torch.equal(torch.sign(got[inf_mask]), torch.sign(want[inf_mask]))

    finite = torch.isfinite(got) & torch.isfinite(want)
    relative = (got[finite] - want[finite]).abs() / (want[finite].abs() + 1e-7)
    threshold = THRESHOLDS[actual.dtype]
    if relative.numel():
        assert relative.mean().item() < threshold
        assert relative.max().item() < 10.0 * threshold


@pytest.mark.parametrize("case", CASES, ids=lambda case: f"case{case['case_id']:02d}")
def test_scaled_public_case(case):
    dtype = DTYPES[case["dtype"][0]]
    shape = reduced_shape(case["input_shape"][0])
    x = _make_input(shape, dtype, case["value_range"], case["note"])
    attrs = case["attrs"]
    expected = golden_exp(x, **attrs)
    actual = cann_bench.exp(x, **attrs)
    assert_matches(actual, expected)


@pytest.mark.parametrize("dtype", list(DTYPES.values()), ids=lambda dtype: str(dtype))
def test_natural_exp_dtypes(dtype):
    torch.manual_seed(0)
    x = (torch.rand(257, dtype=torch.float32) * 8.0 - 4.0).to(dtype)
    assert_matches(cann_bench.exp(x), golden_exp(x))


@pytest.mark.parametrize("base", [-5.0, -1.0, 0.0, 0.5, 1.0, 2.0, 10.0, 1024.0])
@pytest.mark.parametrize("scale", [0.0, 0.5, 1.0, -2.0])
@pytest.mark.parametrize("shift", [0.0, 1.0, -3.5])
def test_attribute_combinations(base, scale, shift):
    torch.manual_seed(1)
    x = (torch.rand(64, dtype=torch.float32) * 6.0 - 3.0).to(torch.float32)
    attrs = {"base": base, "scale": scale, "shift": shift}
    assert_matches(cann_bench.exp(x, **attrs), golden_exp(x, **attrs))


@pytest.mark.parametrize("dtype", list(DTYPES.values()), ids=lambda dtype: str(dtype))
@pytest.mark.parametrize("base", [-1.0, 1.0, 2.0])
def test_special_values(dtype, base):
    x = torch.tensor(
        [float("nan"), float("inf"), float("-inf"), 0.0, -0.0, 1.0, -1.0, 88.0, -88.0],
        dtype=dtype,
    )
    attrs = {"base": base, "scale": 1.0, "shift": 0.0}
    assert_matches(cann_bench.exp(x, **attrs), golden_exp(x, **attrs))


def test_base_fp32_zero_and_inf_boundary():
    x = torch.tensor([-1.0, 0.0, 1.0], dtype=torch.float32)
    for base in (1e-50, 1e40):
        attrs = {"base": base, "scale": 1.0, "shift": 0.0}
        expected = golden_exp(x, **attrs)
        actual = cann_bench.exp(x, **attrs)
        assert_matches(actual, expected)


def test_scale_shift_cancellation():
    x = torch.linspace(-4.0, 4.0, 4001, dtype=torch.float32)
    for base, scale, shift in [
        (-1.0, 0.1, -0.3),
        (-1.0, 1e-8, -1e-8),
        (2.0, 0.25, -1.0),
        (10.0, 1e-3, -1e-3),
    ]:
        attrs = {"base": base, "scale": scale, "shift": shift}
        assert_matches(cann_bench.exp(x, **attrs), golden_exp(x, **attrs))


@pytest.mark.parametrize("dtype", list(DTYPES.values()), ids=lambda dtype: str(dtype))
def test_noncontiguous_and_zero_stride(dtype):
    torch.manual_seed(2)
    source = (torch.rand(7, 11, dtype=torch.float32) * 4.0 - 2.0).to(dtype)
    views = {
        "transpose": source.transpose(0, 1),
        "step_slice": source.reshape(-1)[1::3],
        "permute": source.reshape(1, 7, 11).permute(2, 0, 1),
        "expanded_zero_stride": source[:1, :1].expand(5, 9),
    }
    for view in views.values():
        assert_matches(cann_bench.exp(view), golden_exp(view))


def test_scalar_and_empty():
    for dtype in DTYPES.values():
        scalar = torch.tensor(2.5, dtype=dtype)
        assert cann_bench.exp(scalar).shape == ()
        assert_matches(cann_bench.exp(scalar), golden_exp(scalar))
        for shape in [(0,), (2, 0, 3), (3, 0), (0, 0)]:
            empty = torch.empty(shape, dtype=dtype)
            actual = cann_bench.exp(empty)
            assert actual.shape == shape
            assert actual.dtype == dtype
            assert_matches(actual, golden_exp(empty))


@pytest.mark.parametrize("dtype", [torch.float64, torch.int32, torch.int64, torch.bool, torch.complex64])
def test_unsupported_dtype_rejected(dtype):
    x = torch.zeros(4, dtype=dtype)
    with pytest.raises(TypeError):
        cann_bench.exp(x)


def test_output_is_fresh():
    x = torch.ones(5, dtype=torch.float32)
    actual = cann_bench.exp(x)
    assert actual.data_ptr() != x.data_ptr()
