import importlib
import importlib.util
from pathlib import Path

import pytest
import torch


TASKS = Path(__file__).resolve().parents[1] / "tasks"


def _compare(name, actual, expected, output=0):
    if isinstance(expected, (list, tuple)):
        assert type(actual) is type(expected)
        assert len(actual) == len(expected)
        for index, (a, b) in enumerate(zip(actual, expected)):
            _compare(name, a, b, index)
        return
    assert actual.shape == expected.shape
    assert actual.dtype == expected.dtype
    if name == "dynamic_mx_quant":
        assert torch.equal(actual.view(torch.uint8), expected.view(torch.uint8))
    elif name in ("dynamic_quant", "add_rms_norm_dynamic_quant",
                  "grouped_matmul_swiglu_quant") and output == 0:
        assert (actual.int() - expected.int()).abs().max() <= 1
    elif name == "dequant_swiglu_quant":
        if output == 0:
            diff = (actual.int() - expected.int()).abs()
            assert diff.max() <= 1 and (diff != 0).float().mean() < 1e-3
        else:
            torch.testing.assert_close(actual, expected, rtol=1e-3, atol=1e-5)
    elif not expected.is_floating_point():
        assert torch.equal(actual, expected)
        if name == "moe_gating_top_k_softmax" and output == 2:
            assert actual.stride() == expected.stride()
    else:
        assert torch.equal(torch.isnan(actual), torch.isnan(expected))
        assert torch.equal(torch.isposinf(actual), torch.isposinf(expected))
        assert torch.equal(torch.isneginf(actual), torch.isneginf(expected))
        finite = expected.isfinite()
        a, b = actual[finite].double(), expected[finite].double()
        if b.numel():
            limit = {torch.float16: 2**-10, torch.bfloat16: 2**-7,
                     torch.float32: 2**-13}[expected.dtype]
            if name == "tensor_program_vm":
                limit = {torch.float32: 0.0001, torch.float16: 0.001,
                         torch.bfloat16: 0.008}[expected.dtype]
            rel = (a - b).abs() / (b.abs() + 1e-7)
            if name == "dynamic_quant":
                # The task publishes the metrics, but no limit for FP32 scale.
                # Local deterministic regression only (not an official threshold):
                # this small input is exact under the CPU Triton interpreter.
                print(f"dynamic_quant scale MERE={rel.mean():.9g}, MARE={rel.max():.9g}")
                assert rel.max().item() == 0.0, (
                    "dynamic_quant FP32 scale regressed on the deterministic "
                    "small input; local regression requires exact match, which "
                    "is not an official published threshold"
                )
            else:
                assert rel.mean() < limit and rel.max() < 10 * limit


def check(name, *args, **kwargs):
    path, = TASKS.glob(f"*/{name}/golden.py")
    spec = importlib.util.spec_from_file_location(f"r2_a_golden_{name}", path)
    golden = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(golden)
    expected = getattr(golden, name)(*args, **kwargs)
    actual = getattr(importlib.import_module(f"cann_bench.{name}"), name)(*args, **kwargs)
    _compare(name, actual, expected)


def test_dynamic_quant():
    check("dynamic_quant", torch.tensor([[1., 0.25], [-1., 0.]], dtype=torch.float16).T)


def test_add_rms_norm_dynamic_quant():
    x = torch.tensor([[1., -2., 3., -4.]], dtype=torch.float16)
    check("add_rms_norm_dynamic_quant", x, x / 2, torch.tensor([1., 2., 1., 2.]))


@pytest.mark.parametrize("integer", [False, True])
def test_dequant_swiglu_quant(integer):
    x = torch.tensor([[1, -2, 3, 4], [5, 6, -7, 8]], dtype=torch.int32)
    if integer:
        check("dequant_swiglu_quant", x, torch.full((1, 4), 0.25),
              torch.tensor([0.5, 1.]), torch.tensor([[1., 0.5]]), True)
    else:
        check("dequant_swiglu_quant", x.half())


@pytest.mark.parametrize("tensor_groups", [False, True])
def test_grouped_matmul(tensor_groups):
    x = torch.arange(6, dtype=torch.float16).reshape(2, 3)
    w = torch.arange(12, dtype=torch.float16).reshape(2, 2, 3)
    ends = torch.tensor([1, 2]) if tensor_groups else [1, 2]
    check("grouped_matmul", x, w, torch.ones(2, 2).half(), ends, 0, True)


@pytest.mark.parametrize("dtype", [torch.float16, torch.bfloat16])
def test_q4_0_dequant_matmul(dtype):
    gen = torch.Generator().manual_seed(44)
    x = torch.randn((2, 64), generator=gen).to(dtype)
    q = torch.randint(0, 256, (32, 3), dtype=torch.uint8, generator=gen).T
    scale = torch.rand((3, 2), generator=gen).half() * 0.05
    check("q4_0_dequant_matmul", x, q, scale, 3, 64)


def test_quant_matmul():
    x = torch.arange(12, dtype=torch.int8).reshape(2, 2, 3)
    w = torch.arange(-3, 3, dtype=torch.int8).reshape(3, 2)
    check("quant_matmul", x, w, torch.tensor([0.5, 0.25]), torch.tensor([0.125]),
          torch.tensor([[0.5, 0.25], [0.125, 0.5]]), torch.ones((2, 1, 2), dtype=torch.int32))


def test_weight_quant_batch_matmul():
    x = torch.tensor([[1., -2., 3.]], dtype=torch.float16)
    w = torch.arange(-3, 3, dtype=torch.int8).reshape(3, 2)
    check("weight_quant_batch_matmul", x, w, torch.tensor([[0.5, 0.25]]),
          torch.tensor([0.125, -0.5]), torch.tensor([1., 2.]))


@pytest.mark.parametrize("dtype,axis,mode", [(40, -1, "rint"), (41, 0, "round"),
                                             (35, -1, "floor"), (36, -1, "rint")])
def test_dynamic_mx_quant(dtype, axis, mode):
    x = torch.tensor([[-0., -0.1, 0.6, -1.], [2., -0.25, 0.4, -0.7]], dtype=torch.float16)
    check("dynamic_mx_quant", x, axis=axis, dst_type=dtype, round_mode=mode)


def test_grouped_matmul_swiglu_quant():
    x = torch.tensor([[1, 2], [-2, 3]], dtype=torch.int8)
    w = torch.arange(-5, 11, dtype=torch.int8).reshape(2, 2, 4)
    check("grouped_matmul_swiglu_quant", x, w, torch.full((2, 4), 0.25),
          torch.tensor([0.5, 0.25]), [1, 2])


def test_engram_gate_fusion():
    gen = torch.Generator().manual_seed(5)
    k = torch.randn((1, 2, 1, 4), generator=gen).bfloat16()
    q = torch.randn((1, 2, 1, 4), generator=gen).bfloat16()
    value = torch.rand((1, 2, 4), generator=gen).bfloat16()
    weight = torch.ones(1, 4)
    conv = torch.randn((4, 1, 2), generator=gen)
    state = torch.rand((1, 4, 2), generator=gen).bfloat16()
    check("engram_gate_fusion", k, q, value, weight, weight, weight, conv, state,
          hc_mult=1, hidden_size=4, kernel_size=2, dilation=2)


def test_mhc_post_grad():
    gen = torch.Generator().manual_seed(4)
    dy = torch.randn((1, 2, 2, 5), generator=gen).half()
    x = torch.randn((1, 2, 5, 2), generator=gen).transpose(-1, -2).half()
    h = torch.tensor([[0.75, 0.25], [0.25, 0.75]]).expand(1, 2, 2, 2)
    check("mhc_post_grad", dy, x, h, torch.ones(1, 2, 5).half(), torch.ones(1, 2, 2))


def test_mhc_sinkhorn():
    x = torch.arange(18, dtype=torch.float32).reshape(2, 3, 3).transpose(1, 2) / 10
    check("mhc_sinkhorn", x, iter_step=3)


def test_moe_gating_top_k_softmax():
    x = torch.tensor([[[1., 3., -2.], [4., -1., 2.]]], dtype=torch.float16)
    check("moe_gating_top_k_softmax", x, torch.tensor([[False, True]]), 2)


@pytest.mark.parametrize("scale", [False, True])
def test_moe_re_routing(scale):
    x = torch.arange(12, dtype=torch.float16).reshape(2, 6).T
    counts = torch.tensor([[1, 2], [2, 1]], dtype=torch.int32)
    check("moe_re_routing", x, counts, torch.arange(6, dtype=torch.float32) if scale else None)


def test_tensor_program_vm():
    program = torch.tensor([[0, 2, 0, 1], [1, 2, 2, 1], [2, 1, 2, 0], [3, 0, 1, 0],
                            [4, 2, 0, 2], [5, 2, 2, 1], [6, 2, 1, 0], [7, 1, 2, 0]],
                           dtype=torch.int32)
    x = torch.tensor([[0.25, -0.5, 0.75], [-1., 0.25, 1.], [0., 1., -1.]])
    check("tensor_program_vm", program, x.T)
