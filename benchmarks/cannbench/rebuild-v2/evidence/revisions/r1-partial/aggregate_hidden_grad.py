"""AggregateHiddenGrad: gradients of the width-3 causal grouped conv."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 256


@triton.jit
def _grad_input_kernel(
    go_ptr,
    w_ptr,
    m_ptr,
    gi_ptr,
    T,
    B,
    H,
    gs0,
    gs1,
    gs2,
    ws0,
    ws1,
    ms0,
    ms1,
    HAS_MASK: tl.constexpr,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < T * B * H
    d = offs % H
    rest = offs // H
    b = rest % B
    t = rest // B

    if HAS_MASK:
        mv = tl.load(m_ptr + b * ms0 + t * ms1, mask=mask, other=0)
        keep = mv != 0
    else:
        keep = mask

    w2 = tl.load(w_ptr + 2 * ws0 + d * ws1).to(tl.float32)
    w1 = tl.load(w_ptr + 1 * ws0 + d * ws1).to(tl.float32)
    w0 = tl.load(w_ptr + 0 * ws0 + d * ws1).to(tl.float32)

    go0 = tl.load(
        go_ptr + t * gs0 + b * gs1 + d * gs2, mask=mask & keep, other=0.0
    ).to(tl.float32)
    acc = go0 * w2

    ok1 = (t + 1) < T
    if HAS_MASK:
        m1 = tl.load(m_ptr + b * ms0 + (t + 1) * ms1, mask=mask & ok1, other=0)
        keep1 = ok1 & (m1 != 0)
    else:
        keep1 = ok1
    go1 = tl.load(
        go_ptr + (t + 1) * gs0 + b * gs1 + d * gs2,
        mask=mask & keep1,
        other=0.0,
    ).to(tl.float32)
    acc += go1 * w1

    ok2 = (t + 2) < T
    if HAS_MASK:
        m2 = tl.load(m_ptr + b * ms0 + (t + 2) * ms1, mask=mask & ok2, other=0)
        keep2 = ok2 & (m2 != 0)
    else:
        keep2 = ok2
    go2 = tl.load(
        go_ptr + (t + 2) * gs0 + b * gs1 + d * gs2,
        mask=mask & keep2,
        other=0.0,
    ).to(tl.float32)
    acc += go2 * w0

    store_float(gi_ptr, offs, acc, mask, KIND)


@triton.jit
def _grad_weight_kernel(
    go_ptr,
    in_ptr,
    m_ptr,
    gw_ptr,
    H,
    gs0,
    gs1,
    gs2,
    is0,
    is1,
    is2,
    ws0,
    ws1,
    ms0,
    ms1,
    K_IDX: tl.constexpr,
    OFF: tl.constexpr,
    NT: tl.constexpr,
    B: tl.constexpr,
    HAS_MASK: tl.constexpr,
    W: tl.constexpr,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    k = K_IDX
    d = tl.program_id(0) * BLOCK + tl.arange(0, BLOCK)
    dmask = d < H

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    for t in range(0, NT):
        for b in range(0, B):
            if HAS_MASK:
                mv = tl.load(m_ptr + b * ms0 + (t + OFF) * ms1)
                keep = mv != 0
                go = tl.load(
                    go_ptr + (t + OFF) * gs0 + b * gs1 + d * gs2,
                    mask=dmask & keep,
                    other=0.0,
                ).to(tl.float32)
            else:
                go = tl.load(
                    go_ptr + (t + OFF) * gs0 + b * gs1 + d * gs2,
                    mask=dmask,
                    other=0.0,
                ).to(tl.float32)
            iv = tl.load(
                in_ptr + t * is0 + b * is1 + d * is2, mask=dmask, other=0.0
            ).to(tl.float32)
            acc += go * iv

    # grad_weight is a freshly allocated contiguous [W, H] tensor.
    store_float(gw_ptr, k * H + d, acc, dmask, KIND)


def aggregate_hidden_grad(
    grad_output: torch.Tensor,
    input: torch.Tensor,
    weight: torch.Tensor,
    mask: torch.Tensor = None,
) -> tuple[torch.Tensor, torch.Tensor]:
    if grad_output.dim() != 3 or input.dim() != 3:
        raise ValueError("grad_output and input must be [T, B, D]")
    if weight.dim() != 2:
        raise ValueError("weight must be [3, D]")
    T, B, H = grad_output.shape
    if tuple(input.shape) != (T, B, H):
        raise ValueError("input shape must match grad_output")
    if tuple(weight.shape) != (3, H):
        raise ValueError("weight shape must be [3, D]")

    kind = float_kind(grad_output.dtype)
    grad_input = torch.empty(
        grad_output.shape, dtype=grad_output.dtype, device=grad_output.device
    )
    # Golden casts both outputs to grad_output.dtype.
    grad_weight = torch.empty(
        weight.shape, dtype=grad_output.dtype, device=grad_output.device
    )

    if grad_output.numel() == 0:
        return grad_input, grad_weight

    ms0 = ms1 = 0
    has_mask = mask is not None
    if has_mask:
        if tuple(mask.shape) != (B, T):
            raise ValueError("mask must be [B, T]")
        ms0, ms1 = mask.stride()

    n = T * B * H
    _grad_input_kernel[(triton.cdiv(n, _BLOCK),)](
        grad_output,
        weight,
        mask if has_mask else grad_output,
        grad_input,
        T,
        B,
        H,
        grad_output.stride(0),
        grad_output.stride(1),
        grad_output.stride(2),
        weight.stride(0),
        weight.stride(1),
        ms0,
        ms1,
        HAS_MASK=has_mask,
        KIND=kind,
        BLOCK=_BLOCK,
    )

    for k_idx in range(3):
        _grad_weight_kernel[(triton.cdiv(H, _BLOCK),)](
            grad_output,
        input,
        mask if has_mask else grad_output,
        grad_weight,
        H,
        grad_output.stride(0),
        grad_output.stride(1),
        grad_output.stride(2),
        input.stride(0),
        input.stride(1),
        input.stride(2),
        weight.stride(0),
        weight.stride(1),
        ms0,
        ms1,
        K_IDX=k_idx,
        OFF=2 - k_idx,
        NT=T - (2 - k_idx),
        B=B,
        HAS_MASK=has_mask,
        W=3,
        KIND=kind,
        BLOCK=_BLOCK,
        )
    return grad_input, grad_weight
