import torch
import triton
import triton.language as tl

from ._r2_a_matmul import matmul
from ._r2_a_quant import quantize


@triton.jit
def _activate(X, Y, SCALE, H: tl.constexpr, B: tl.constexpr):
    row = tl.program_id(0)
    d = tl.arange(0, B)
    a = tl.load(X + row * 2 * H + d, d < H, 0)
    b = tl.load(X + row * 2 * H + H + d, d < H, 0)
    v = a / (1 + tl.exp(-a)) * b
    q, scale = quantize(v, d < H, True, 1.1754943508222875e-38)
    tl.store(Y + row * H + d, q, d < H)
    tl.store(SCALE + row, scale)


def grouped_matmul_swiglu_quant(x, weight, weight_scale, x_scale, group_list):
    m, k = x.shape
    experts, wk, n = weight.shape
    assert wk == k and n % 2 == 0
    if isinstance(group_list, torch.Tensor):
        assert group_list.numel() == experts
        m = int(group_list[-1].item())
        launches = [(0, m, weight, weight_scale)]
        groups, stride = experts, group_list.stride(0)
    else:
        ends = list(group_list)
        assert len(ends) == experts
        m = ends[-1]
        launches = [(s, e, weight[g], weight_scale[g])
                    for g, (s, e) in enumerate(zip([0, *ends[:-1]], ends))]
        group_list = None
        groups, stride = 0, 0
    assert m == x.size(0), "group_list must cover the initialized rows"
    tmp = torch.empty((m, n), dtype=torch.float32, device=x.device)
    y = torch.empty((m, n // 2), dtype=torch.int8, device=x.device)
    scale = torch.empty((m,), dtype=torch.float32, device=x.device)
    for start, end, w, s in launches:
        if end > start:
            matmul[((end - start) * n,)](
                x, w, s, None, x_scale, None, tmp, group_list,
                (), x.stride(), w.stride(), s.stride(), (), (x_scale.stride(0), 0),
                (), (), (), end - start, n, k, 32, 4, False, False, 0,
                start, groups, stride, enable_fp_fusion=False,
            )
    if m:
        _activate[(m,)](tmp, y, scale, n // 2, triton.next_power_of_2(n // 2))
    return y, scale
