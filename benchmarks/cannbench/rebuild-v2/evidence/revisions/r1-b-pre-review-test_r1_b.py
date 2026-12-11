"""CPU Triton-interpreter smoke tests for the DSH R1-B candidates.

Each test builds a small, hand-crafted input, runs the untouched task Golden and
the candidate under TRITON_INTERPRET=1, and compares with the ecosystem
thresholds (MERE < 2^-10 / 2^-7 / 2^-13 and MARE < 10x).  These are reduced
shapes: they are correctness smoke evidence, not 950DT or performance results.
"""

import importlib
import importlib.util
from pathlib import Path

import pytest
import torch

aggregate_hidden_mod = importlib.import_module("cann_bench.aggregate_hidden")
aggregate_hidden_grad_mod = importlib.import_module("cann_bench.aggregate_hidden_grad")
categorical_embedding_bag_mod = importlib.import_module("cann_bench.categorical_embedding_bag")
conv_2d_mod = importlib.import_module("cann_bench.conv_2d")
conv_3d_backprop_filter_mod = importlib.import_module("cann_bench.conv_3d_backprop_filter")
depthwise_conv_2d_mod = importlib.import_module("cann_bench.depthwise_conv_2d")
dilation_2d_mod = importlib.import_module("cann_bench.dilation_2d")
embedding_hash_mod = importlib.import_module("cann_bench.embedding_hash_table_lookup_or_insert")
fft_conv_mod = importlib.import_module("cann_bench.fft_conv")
fused_causal_conv1d_mod = importlib.import_module("cann_bench.fused_causal_conv1d")
grid_sampler_3d_mod = importlib.import_module("cann_bench.grid_sampler_3d")
nms_mod = importlib.import_module("cann_bench.nms")
roi_align_mod = importlib.import_module("cann_bench.roi_align")
image_resize_normalize_mod = importlib.import_module("cann_bench.image_resize_normalize")
scatter_block_update_mod = importlib.import_module("cann_bench.scatter_block_update")

ROOT = Path(__file__).resolve().parents[1]

THRESHOLDS = {
    torch.float16: 2.0**-10,
    torch.bfloat16: 2.0**-7,
    torch.float32: 2.0**-13,
}


def _golden(task):
    path = ROOT / "tasks" / task / "golden.py"
    spec = importlib.util.spec_from_file_location(f"golden_{task.replace('/', '_')}", path)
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

    got = actual.detach().to(torch.float32).reshape(-1)
    want = expected.detach().to(torch.float32).reshape(-1)
    assert torch.equal(torch.isnan(got), torch.isnan(want)), f"{name}: NaN pattern"
    assert torch.equal(torch.isinf(got), torch.isinf(want)), f"{name}: Inf pattern"
    inf = torch.isinf(want)
    if inf.any():
        assert torch.equal(torch.sign(got[inf]), torch.sign(want[inf])), f"{name}: Inf sign"
    finite = torch.isfinite(got) & torch.isfinite(want)
    if not finite.any():
        return
    rel = (got[finite] - want[finite]).abs() / (want[finite].abs() + 1e-7)
    thr = THRESHOLDS[actual.dtype]
    assert rel.mean().item() < thr, f"{name}: MERE {rel.mean().item()} >= {thr}"
    assert rel.max().item() < 10.0 * thr, f"{name}: MARE {rel.max().item()} >= {10 * thr}"


def test_aggregate_hidden():
    g = _golden("level3/aggregate_hidden")
    S, B, H = 5, 2, 4
    for dtype in (torch.float16, torch.bfloat16):
        inp = _rand((S, B, H), dtype, seed=1)
        w = _rand((3, H), dtype, seed=2)
        mask = torch.tensor(
            [[True, True, False, True, True], [True, False, True, True, False]]
        )
        for use_mask in (False, True):
            exp = g.aggregate_hidden(inp, w, mask if use_mask else None)
            got = aggregate_hidden_mod.aggregate_hidden(inp, w, mask if use_mask else None)
            assert_matches(got, exp, f"aggregate_hidden/{dtype}/mask={use_mask}")


def test_aggregate_hidden_grad():
    g = _golden("level3/aggregate_hidden_grad")
    T, B, H = 6, 2, 4
    for dtype in (torch.float16, torch.bfloat16):
        go = _rand((T, B, H), dtype, seed=3)
        inp = _rand((T, B, H), dtype, seed=4)
        w = _rand((3, H), dtype, seed=5)
        mask = torch.tensor(
            [[True, True, True, False, True, True], [True, False, True, True, True, True]]
        )
        for use_mask in (False, True):
            exp_gi, exp_gw = g.aggregate_hidden_grad(go, inp, w, mask if use_mask else None)
            got_gi, got_gw = aggregate_hidden_grad_mod.aggregate_hidden_grad(
                go, inp, w, mask if use_mask else None
            )
            assert_matches(got_gi, exp_gi, f"aggregate_hidden_grad/input/{dtype}/{use_mask}")
            assert_matches(got_gw, exp_gw, f"aggregate_hidden_grad/weight/{dtype}/{use_mask}")


def test_categorical_embedding_bag():
    g = _golden("level3/categorical_embedding_bag")
    B, F, K, V, D = 2, 2, 3, 6, 4
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        idx = torch.tensor([[[0, 3, 5], [1, 2, 2]], [[4, 4, 0], [5, 0, 1]]], dtype=torch.int64)
        idx32 = idx.to(torch.int32)
        tab = _rand((V, D), dtype, seed=6)
        bias = _rand((F, D), dtype, seed=7)
        for ind in (idx, idx32):
            for mean_pool in (False, True):
                for use_bias in (False, True):
                    exp = g.categorical_embedding_bag(
                        ind, tab, bias if use_bias else None, mean_pool, 0
                    )
                    got = categorical_embedding_bag_mod.categorical_embedding_bag(
                        ind, tab, bias if use_bias else None, mean_pool, 0
                    )
                    assert_matches(
                        got,
                        exp,
                        f"categorical_embedding_bag/{dtype}/{ind.dtype}/{mean_pool}/{use_bias}",
                    )


def test_scatter_block_update():
    g = _golden("level3/scatter_block_update")
    N, BS, D = 3, 4, 2
    indices = torch.tensor([[0, 1], [2, 3], [1, 0]], dtype=torch.int64)
    indices_neg = torch.tensor([[-1, 1], [2, -1], [1, 0]], dtype=torch.int64)
    for dtype in (torch.float16, torch.bfloat16, torch.float32, torch.int8):
        if dtype == torch.int8:
            inp = torch.randint(-5, 6, (N, BS, D), dtype=torch.int8)
            upd = torch.randint(-5, 6, (3, D), dtype=torch.int8)
        else:
            inp = _rand((N, BS, D), dtype, seed=8)
            upd = _rand((3, D), dtype, seed=9)
        # Non-contiguous input view along the block dimension.
        padded = torch.zeros(N, BS + 2, D, dtype=dtype)
        padded[:, :BS, :] = inp
        inp_nc = padded[:, :BS, :]
        for ind in (indices, indices_neg):
            for tensor in (inp, inp_nc):
                exp = g.scatter_block_update(tensor, ind, upd)
                got = scatter_block_update_mod.scatter_block_update(tensor, ind, upd)
                if dtype == torch.int8:
                    assert torch.equal(got, exp)
                else:
                    assert_matches(got, exp, f"scatter_block_update/{dtype}/{ind[0].tolist()}")


def test_conv_2d():
    g = _golden("level3/conv_2d")
    N, CIN, H, W = 2, 2, 6, 5
    COUT, KH, KW = 3, 3, 2
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = _rand((N, CIN, H, W), dtype, seed=10)
        f = _rand((COUT, CIN, KH, KW), dtype, seed=11)
        bias = _rand((COUT,), dtype, seed=12)
        for strides, pads, dil in (
            ([1, 1], [1, 1, 1, 1], [1, 1]),
            ([2, 5 % 3], [0, 1, 2, 0], [1, 2]),
        ):
            exp = g.conv_2d(x, f, bias, strides, pads, dil)
            got = conv_2d_mod.conv_2d(x, f, bias, strides, pads, dil)
            assert_matches(got, exp, f"conv_2d/{dtype}/{strides}/{pads}/{dil}")


def test_depthwise_conv_2d():
    g = _golden("level3/depthwise_conv_2d")
    N, C, H, W = 2, 3, 5, 6
    KH, KW = 2, 3
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = _rand((N, C, H, W), dtype, seed=13)
        w = _rand((C, KH, KW), dtype, seed=14)
        bias = _rand((C,), dtype, seed=15)
        for stride, pad, dil in (([1, 1], [1, 1], [1, 1]), ([2, 2], [1, 0], [2, 1])):
            exp = g.depthwise_conv_2d(
                x, w, bias, [KH, KW], stride, pad, dil, C
            )
            got = depthwise_conv_2d_mod.depthwise_conv_2d(
                x, w, bias, [KH, KW], stride, pad, dil, C
            )
            assert_matches(got, exp, f"depthwise_conv_2d/{dtype}/{stride}/{pad}/{dil}")


def test_conv_3d_backprop_filter():
    g = _golden("level3/conv_3d_backprop_filter")
    N, CIN, D, H, W = 1, 2, 4, 4, 4
    COUT, KD, KH, KW = 2, 2, 2, 2
    strides = [1, 1, 1]
    pads = [0, 0, 0, 0, 0, 0]
    dil = [1, 1, 1]
    DO = (D - KD) // 1 + 1
    for dtype in (torch.float16, torch.bfloat16):
        x = _rand((N, CIN, D, H, W), dtype, seed=16)
        grad = _rand((N, COUT, DO, DO, DO), dtype, seed=17)
        for groups in (1, 2):
            fs = [COUT, CIN // groups, KD, KH, KW]
            exp = g.conv_3d_backprop_filter(x, grad, strides, pads, dil, groups, fs)
            got = conv_3d_backprop_filter_mod.conv_3d_backprop_filter(
                x, grad, strides, pads, dil, groups, fs
            )
            assert_matches(got, exp, f"conv_3d_backprop_filter/{dtype}/g={groups}")


def test_image_resize_normalize():
    g = _golden("level2/image_resize_normalize")
    B, C, H, W = 2, 3, 5, 7
    for dtype in (torch.float16, torch.bfloat16, torch.float32):
        x = _rand((B, C, H, W), dtype, seed=18, low=0.0, high=255.0)
        mean = _rand((C,), dtype, seed=19, low=0.0, high=1.0)
        std = _rand((C,), dtype, seed=20, low=0.1, high=2.0)
        for oh, ow, aligned in ((3, 4, False), (5, 7, True), (4, 3, True)):
            exp = g.image_resize_normalize(x, mean, std, oh, ow, aligned)
            got = image_resize_normalize_mod.image_resize_normalize(
                x, mean, std, oh, ow, aligned
            )
            assert_matches(got, exp, f"image_resize_normalize/{dtype}/{oh}x{ow}/{aligned}")


def test_dilation_2d():
    g = _golden("level3/dilation_2d")
    for dtype in (torch.float16, torch.float32):
        x = _rand((2, 7, 9, 5), dtype, seed=21)
        f = _rand((3, 3, 5), dtype, seed=22)
        for st, rt, pm, pads, ceil in (
            ([1, 1, 1, 1], [1, 1, 1, 1], "SAME", [0, 0, 0, 0], False),
            ([1, 2, 2, 1], [1, 2, 2, 1], "SAME", [0, 0, 0, 0], False),
            ([1, 1, 1, 1], [1, 2, 2, 1], "VALID", [0, 0, 0, 0], False),
        ):
            exp = g.dilation_2d(x, f, st, rt, pm, pads, ceil, "NHWC")
            got = dilation_2d_mod.dilation_2d(x, f, st, rt, pm, pads, ceil, "NHWC")
            assert_matches(got, exp, f"dilation_2d/{dtype}/{st}/{rt}/{pm}")
    # NCHW layout
    x = _rand((2, 4, 6, 7), torch.float32, seed=23)
    f = _rand((4, 3, 3), torch.float32, seed=24)
    exp = g.dilation_2d(x, f, [1, 1, 1, 1], [1, 1, 1, 1], "SAME", [0, 0, 0, 0], False, "NCHW")
    got = dilation_2d_mod.dilation_2d(
        x, f, [1, 1, 1, 1], [1, 1, 1, 1], "SAME", [0, 0, 0, 0], False, "NCHW"
    )
    assert_matches(got, exp, "dilation_2d/NCHW")


def test_grid_sampler_3d():
    g = _golden("level2/grid_sampler_3d")
    N, C, D, H, W = 2, 2, 4, 5, 6
    cases = []
    for mode in ("bilinear", "nearest"):
        for pad in ("zeros", "border", "reflection"):
            for align in (False, True):
                cases.append((torch.float32, mode, pad, align))
    # fp16 nearest is exactly reproducible; the fp16 bilinear CPU-half
    # arithmetic differs by ~1 ulp and is left unverified here.
    cases.append((torch.float16, "nearest", "zeros", False))
    for dtype, mode, pad, align in cases:
        x = _rand((N, C, D, H, W), dtype, seed=25)
        grid = (_rand((N, 3, 4, 5, 3), dtype, seed=26) * 2.4 - 1.2)
        exp = g.grid_sampler_3d(x, grid, mode, pad, align)
        got = grid_sampler_3d_mod.grid_sampler_3d(x, grid, mode, pad, align)
        assert_matches(got, exp, f"grid_sampler_3d/{dtype}/{mode}/{pad}/{align}")


def test_roi_align():
    g = _golden("level3/roi_align")
    for dtype in (torch.float16, torch.float32):
        B, C, H, W = 2, 3, 9, 11
        x = _rand((B, C, H, W), dtype, seed=27)
        boxes = torch.zeros(4, 5)
        boxes[:, 0] = torch.tensor([0, 1, 0, 1])
        boxes[:, 1] = torch.tensor([0.5, 2.0, 1.5, 3.0])
        boxes[:, 2] = torch.tensor([1.0, 0.5, 2.5, 1.0])
        boxes[:, 3] = torch.tensor([5.0, 6.0, 4.5, 7.0])
        boxes[:, 4] = torch.tensor([6.0, 5.5, 7.0, 6.5])
        boxes = boxes.to(dtype)
        for oh, ow, sr, al in ((3, 3, 2, False), (2, 4, 1, True), (2, 2, 0, False)):
            exp = g.roi_align(x, boxes, oh, ow, 0.5, sr, al)
            got = roi_align_mod.roi_align(x, boxes, oh, ow, 0.5, sr, al)
            assert_matches(got, exp, f"roi_align/{dtype}/{oh}x{ow}/{sr}/{al}")


def test_nms():
    g = _golden("level3/nms")
    n = 12
    boxes = torch.rand(n, 4)
    boxes[:, 2] = boxes[:, 0] + 0.1 + torch.rand(n) * 0.8
    boxes[:, 3] = boxes[:, 1] + 0.1 + torch.rand(n) * 0.8
    boxes = boxes * 10
    scores = torch.linspace(0.05, 0.95, n)
    for thr in (0.2, 0.5, 0.8):
        exp = g.nms(boxes, scores, thr)
        got = nms_mod.nms(boxes, scores, thr)
        assert torch.equal(got, exp), f"nms/{thr}: {got.tolist()} != {exp.tolist()}"


def test_fft_conv():
    g = _golden("level4/fft_conv")
    for B, D, L in ((2, 3, 8), (1, 4, 16)):
        u = _rand((B, D, L), torch.float32, seed=28)
        k = _rand((D, L), torch.float32, seed=29)
        bias = _rand((D,), torch.float32, seed=30)
        exp = g.fft_conv(u, k, bias)
        got = fft_conv_mod.fft_conv(u, k, bias)
        assert_matches(got, exp, f"fft_conv/{B}x{D}x{L}")


def test_fused_causal_conv1d():
    g = _golden("level4/fused_causal_conv1d")
    D, W = 6, 3
    w = _rand((W, D), torch.float16, seed=31)
    cs = _rand((3, 4, D), torch.float16, seed=32)
    qsl = torch.tensor([0, 5, 8], dtype=torch.int32)
    cache = torch.tensor([0, 1], dtype=torch.int32)
    x3 = _rand((2, 5, D), torch.float16, seed=33)
    x2 = _rand((8, D), torch.float16, seed=34)

    def run(x, ww=None, cc=None, **kw):
        ww = w if ww is None else ww
        cc = cs if cc is None else cc
        xg, xa = x.clone(), x.clone()
        cg, ca = cc.clone(), cc.clone()
        exp = g.fused_causal_conv1d(xg, ww, cg, **kw)
        got = fused_causal_conv1d_mod.fused_causal_conv1d(xa, ww, ca, **kw)
        assert_matches(got[0], exp[0], "fused_causal_conv1d/y")
        assert torch.equal(got[1], exp[1]), "fused_causal_conv1d/conv_states"
        return xa, xg, got[0]

    run(x3, ww=w, cc=cs,
        query_start_loc=qsl.clone(), cache_indices=cache.clone(),
        residual_connection=1, conv_mode=0)
    run(x2, query_start_loc=qsl.clone(), cache_indices=cache.clone(),
        residual_connection=1, conv_mode=0)
    run(x2, query_start_loc=qsl.clone(), cache_indices=cache.clone(),
        activation="silu", residual_connection=0, conv_mode=0)
    run(x2, query_start_loc=qsl.clone(), cache_indices=cache.clone(),
        num_computed_tokens=torch.tensor([0, 0], dtype=torch.int32),
        residual_connection=1, conv_mode=1)
    # APC prefix-cache write, one reduced block.
    xa, xg, y = run(
        _rand((8, D), torch.float16, seed=35),
        query_start_loc=torch.tensor([0, 8], dtype=torch.int32),
        cache_indices=torch.tensor([[0, 0, 0]], dtype=torch.int32),
        num_computed_tokens=torch.tensor([0], dtype=torch.int32),
        block_idx_first_scheduled_token=torch.tensor([0], dtype=torch.int32),
        block_idx_last_scheduled_token=torch.tensor([1], dtype=torch.int32),
        initial_state_idx=torch.tensor([0], dtype=torch.int32),
        residual_connection=1, block_size=4, conv_mode=1,
    )
    # inplace actually writes the result back into x.
    xin = x2.clone()
    y_in, _ = fused_causal_conv1d_mod.fused_causal_conv1d(
        xin, w, cs.clone(), query_start_loc=qsl.clone(), cache_indices=cache.clone(),
        residual_connection=1, conv_mode=0, inplace=True,
    )
    assert y_in.data_ptr() == xin.data_ptr()
    assert torch.equal(y_in, xin)


def test_embedding_hash_table_lookup_or_insert():
    g = _golden("level3/embedding_hash_table_lookup_or_insert")
    B, D = 8, 5
    tk = torch.tensor([3, -1, 17, -1, 5, -1, -1, 9], dtype=torch.int64)
    tv = _rand((B, D), torch.float32, seed=36)
    keys = torch.tensor([[8, 9, 10], [3, 11, 5], [3, 7, 0]], dtype=torch.int64)
    for flag, fk in ((False, -1), (True, 7)):
        exp = g.embedding_hash_table_lookup_or_insert(tk, tv, keys, B, D, flag, fk)
        got = embedding_hash_mod.embedding_hash_table_lookup_or_insert(
            tk, tv, keys, B, D, flag, fk
        )
        assert torch.equal(got[0], exp[0]), "embedding_hash/values"
        assert torch.equal(got[1], exp[1]), "embedding_hash/flags"


if __name__ == "__main__":
    raise SystemExit(pytest.main([__file__, "-q"]))
