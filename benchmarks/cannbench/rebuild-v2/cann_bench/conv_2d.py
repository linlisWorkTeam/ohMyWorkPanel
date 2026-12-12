"""Conv2D: naive direct convolution (NCHW, cross-correlation) in Triton."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 128


@triton.jit
def _conv2d_kernel(
    x_ptr,
    f_ptr,
    b_ptr,
    y_ptr,
    N,
    CIN: tl.constexpr,
    H,
    W,
    COUT,
    KH: tl.constexpr,
    KW: tl.constexpr,
    OH,
    OW,
    SH,
    SW,
    PH,
    PW,
    DH,
    DW,
    xs0,
    xs1,
    xs2,
    xs3,
    fs0,
    fs1,
    fs2,
    fs3,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < N * COUT * OH * OW
    ow = offs % OW
    rest = offs // OW
    oh = rest % OH
    rest = rest // OH
    co = rest % COUT
    n = rest // COUT

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    for ci in range(0, CIN):
        for kh in range(0, KH):
            for kw in range(0, KW):
                ih = oh * SH - PH + kh * DH
                iw = ow * SW - PW + kw * DW
                valid = mask & (ih >= 0) & (ih < H) & (iw >= 0) & (iw < W)
                xv = tl.load(
                    x_ptr + n * xs0 + ci * xs1 + ih * xs2 + iw * xs3,
                    mask=valid,
                    other=0.0,
                ).to(tl.float32)
                fv = tl.load(
                    f_ptr + co * fs0 + ci * fs1 + kh * fs2 + kw * fs3,
                    mask=mask,
                    other=0.0,
                ).to(tl.float32)
                acc += xv * fv

    bv = tl.load(b_ptr + co, mask=mask, other=0.0).to(tl.float32)
    acc += bv
    store_float(y_ptr, offs, acc, mask, KIND)


def conv_2d(
    x: torch.Tensor,
    filter: torch.Tensor,
    bias: torch.Tensor,
    strides: list,
    pads: list,
    dilations: list = [1, 1],
) -> torch.Tensor:
    if x.dim() != 4 or filter.dim() != 4:
        raise ValueError("x must be [N,C,H,W] and filter must be [C_out,C_in,K_h,K_w]")
    N, CIN, H, W = x.shape
    COUT, FCIN, KH, KW = filter.shape
    if FCIN != CIN:
        raise ValueError("filter C_in must equal x C_in")

    sh, sw = int(strides[0]), int(strides[1])
    pt, pb, pl, pr = (int(v) for v in pads)
    dh, dw = int(dilations[0]), int(dilations[1])
    OH = (H + pt + pb - dh * (KH - 1) - 1) // sh + 1
    OW = (W + pl + pr - dw * (KW - 1) - 1) // sw + 1
    if OH <= 0 or OW <= 0:
        raise ValueError("computed output size must be positive")

    out = torch.empty((N, COUT, OH, OW), dtype=x.dtype, device=x.device)
    total = N * COUT * OH * OW
    if total:
        _conv2d_kernel[(triton.cdiv(total, _BLOCK),)](
            x,
            filter,
            bias,
            out,
            N,
            CIN,
            H,
            W,
            COUT,
            KH,
            KW,
            OH,
            OW,
            sh,
            sw,
            pt,
            pl,
            dh,
            dw,
            x.stride(0),
            x.stride(1),
            x.stride(2),
            x.stride(3),
            filter.stride(0),
            filter.stride(1),
            filter.stride(2),
            filter.stride(3),
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
