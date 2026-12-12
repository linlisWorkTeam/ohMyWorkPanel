import math

import torch
import triton
import triton.language as tl

from ._r2_a_quant import cast_float, row_offset


@triton.jit
def _route(X, F, Y, I, R, PREFIX: tl.constexpr, XS: tl.constexpr,
           FS: tl.constexpr, N: tl.constexpr, E: tl.constexpr, K: tl.constexpr,
           B: tl.constexpr, FINISHED: tl.constexpr):
    row = tl.program_id(0)
    j = tl.arange(0, B)
    logits = tl.load(X + row_offset(row, PREFIX, XS) + j * XS[-1], j < E,
                     -float("inf")).to(tl.float32)
    maximum = tl.max(tl.where(logits == logits, logits, -float("inf")), 0)
    maximum = tl.where(tl.sum((logits != logits).to(tl.int32), 0) > 0, float("nan"), maximum)
    exp = tl.exp(logits - maximum)
    exp = tl.where(j < E, exp, 0)
    values = cast_float(exp / tl.sum(exp, 0), X.dtype.element_ty).to(tl.float32)
    available = j < E
    done = False
    if FINISHED:
        done = tl.load(F + row_offset(row, PREFIX, FS))
    for k in range(K):
        scores = tl.where(available, tl.where(values == values, values, float("inf")),
                          -float("inf"))
        index = tl.argmax(scores, 0, tie_break_left=True)
        value = tl.max(tl.where(j == index, scores, -float("inf")), 0)
        value = tl.where(value == float("inf"), float("nan"), value)
        tl.store(Y + row * K + k, value)
        tl.store(I + row * K + k, tl.where(done, E, index))
        tl.store(R + k * N + row, k * N + row)
        available &= j != index


def moe_gating_top_k_softmax(x, finished=None, k=1):
    prefix = tuple(x.shape[:-1])
    n = math.prod(prefix)
    e = x.size(-1)
    if not 0 <= k <= e:
        raise RuntimeError("selected index k out of range")
    shape = (*prefix, k)
    strides = (*tuple(math.prod(prefix[i + 1:]) for i in range(len(prefix))), n)
    y = torch.empty(shape, device=x.device, dtype=x.dtype)
    indices = torch.empty(shape, device=x.device, dtype=torch.int32)
    rows = torch.empty_strided(shape, strides, device=x.device, dtype=torch.int32)
    if n and k:
        _route[(n,)](x, finished, y, indices, rows, prefix, x.stride(),
                     finished.stride() if finished is not None else (), n, e, k,
                     triton.next_power_of_2(e), finished is not None)
    return y, indices, rows
