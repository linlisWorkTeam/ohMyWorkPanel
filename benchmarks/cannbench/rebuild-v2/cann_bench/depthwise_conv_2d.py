"""DepthwiseConv2D: per-channel 2D convolution with symmetric padding."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 128


@triton.jit
def _depthwise_conv2d_kernel(
    x_ptr,
    w_ptr,
    b_ptr,
    y_ptr,
    N,
    C,
    H,
    W,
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
    ws0,
    ws1,
    ws2,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < N * C * OH * OW
    ow = offs % OW
    rest = offs // OW
    oh = rest % OH
    rest = rest // OH
    c = rest % C
    n = rest // C

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    for kh in range(0, KH):
        for kw in range(0, KW):
            ih = oh * SH - PH + kh * DH
            iw = ow * SW - PW + kw * DW
            valid = mask & (ih >= 0) & (ih < H) & (iw >= 0) & (iw < W)
            xv = tl.load(
                x_ptr + n * xs0 + c * xs1 + ih * xs2 + iw * xs3,
                mask=valid,
                other=0.0,
            ).to(tl.float32)
            wv = tl.load(w_ptr + c * ws0 + kh * ws1 + kw * ws2, mask=mask, other=0.0).to(
                tl.float32
            )
            acc += xv * wv

    bv = tl.load(b_ptr + c, mask=mask, other=0.0).to(tl.float32)
    acc += bv
    store_float(y_ptr, offs, acc, mask, KIND)


def depthwise_conv_2d(
    x: torch.Tensor,
    weight: torch.Tensor,
    bias: torch.Tensor,
    kernelSize: list,
    stride: list,
    padding: list,
    dilation: list,
    groups: int,
) -> torch.Tensor:
    if x.dim() != 4 or weight.dim() != 3:
        raise ValueError("x must be [N,C,H,W] and weight must be [C,K_h,K_w]")
    N, C, H, W = x.shape
    if tuple(weight.shape) != (C, int(kernelSize[0]), int(kernelSize[1])):
        raise ValueError("weight shape must match [C, kernelSize]")
    if int(groups) != C:
        raise ValueError("depthwise convolution requires groups == C")

    KH, KW = int(kernelSize[0]), int(kernelSize[1])
    sh, sw = int(stride[0]), int(stride[1])
    ph, pw = int(padding[0]), int(padding[1])
    dh, dw = int(dilation[0]), int(dilation[1])
    OH = (H + 2 * ph - dh * (KH - 1) - 1) // sh + 1
    OW = (W + 2 * pw - dw * (KW - 1) - 1) // sw + 1
    if OH <= 0 or OW <= 0:
        raise ValueError("computed output size must be positive")

    out = torch.empty((N, C, OH, OW), dtype=x.dtype, device=x.device)
    total = N * C * OH * OW
    if total:
        _depthwise_conv2d_kernel[(triton.cdiv(total, _BLOCK),)](
            x,
            weight,
            bias,
            out,
            N,
            C,
            H,
            W,
            KH,
            KW,
            OH,
            OW,
            sh,
            sw,
            ph,
            pw,
            dh,
            dw,
            x.stride(0),
            x.stride(1),
            x.stride(2),
            x.stride(3),
            weight.stride(0),
            weight.stride(1),
            weight.stride(2),
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
