"""AggregateHidden: width-3 grouped causal conv over [S, B, H] hidden states."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 256


@triton.jit
def _aggregate_hidden_kernel(
    x_ptr,
    w_ptr,
    m_ptr,
    y_ptr,
    S,
    B,
    H,
    xs0,
    xs1,
    xs2,
    ws0,
    ws1,
    ms0,
    ms1,
    HAS_MASK: tl.constexpr,
    W: tl.constexpr,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < S * B * H
    h = offs % H
    rest = offs // H
    b = rest % B
    s = rest // B

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    for k in tl.static_range(W):
        t = s - k
        valid = t >= 0
        xv = tl.load(
            x_ptr + t * xs0 + b * xs1 + h * xs2,
            mask=mask & valid,
            other=0.0,
        ).to(tl.float32)
        wv = tl.load(w_ptr + (W - 1 - k) * ws0 + h * ws1).to(tl.float32)
        acc += xv * wv

    if HAS_MASK:
        mv = tl.load(m_ptr + b * ms0 + s * ms1, mask=mask, other=0)
        acc = tl.where(mv != 0, acc, 0.0)

    store_float(y_ptr, offs, acc, mask, KIND)


def aggregate_hidden(
    input: torch.Tensor,
    weight: torch.Tensor,
    mask: torch.Tensor = None,
) -> torch.Tensor:
    if input.dim() != 3:
        raise ValueError("input must be [S, B, H]")
    if weight.dim() != 2:
        raise ValueError("weight must be [W, H]")
    S, B, H = input.shape
    if weight.shape[1] != H:
        raise ValueError("weight second dimension must equal H")

    out = torch.empty(input.shape, dtype=input.dtype, device=input.device)
    n = S * B * H
    if n == 0:
        return out

    ws0, ws1 = weight.stride()
    if mask is not None:
        if tuple(mask.shape) != (B, S):
            raise ValueError("mask must be [B, S]")
        ms0, ms1 = mask.stride()
    else:
        ms0 = ms1 = 0

    _aggregate_hidden_kernel[(triton.cdiv(n, _BLOCK),)](
        input,
        weight,
        mask if mask is not None else input,
        out,
        S,
        B,
        H,
        input.stride(0),
        input.stride(1),
        input.stride(2),
        ws0,
        ws1,
        ms0,
        ms1,
        HAS_MASK=mask is not None,
        W=weight.shape[0],
        KIND=float_kind(input.dtype),
        BLOCK=_BLOCK,
    )
    return out
