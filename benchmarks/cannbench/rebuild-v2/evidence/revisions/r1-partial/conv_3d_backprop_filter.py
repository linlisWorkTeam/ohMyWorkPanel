"""Conv3DBackpropFilter: filter gradient of a 3D convolution."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 64


@triton.jit
def _conv3d_bp_filter_kernel(
    x_ptr,
    g_ptr,
    y_ptr,
    N: tl.constexpr,
    CIN,
    D,
    H,
    W,
    COUT,
    CIN_G,
    GOUT_G,
    KD,
    KH,
    KW,
    GDO: tl.constexpr,
    GDH: tl.constexpr,
    GDW: tl.constexpr,
    SD,
    SH,
    SW,
    PD,
    PH,
    PW,
    DD,
    DH,
    DW,
    xs0,
    xs1,
    xs2,
    xs3,
    xs4,
    gs0,
    gs1,
    gs2,
    gs3,
    gs4,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    total = COUT * CIN_G * KD * KH * KW
    mask = offs < total
    kw = offs % KW
    rest = offs // KW
    kh = rest % KH
    rest = rest // KH
    kd = rest % KD
    rest = rest // KD
    ci_l = rest % CIN_G
    co = rest // CIN_G

    gidx = co // GOUT_G
    ci = gidx * CIN_G + ci_l

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    for n in range(0, N):
        for od in range(0, GDO):
            id_ = od * SD + kd * DD - PD
            for oh in range(0, GDH):
                ih = oh * SH + kh * DH - PH
                for ow in range(0, GDW):
                    iw = ow * SW + kw * DW - PW
                    valid = (
                        mask
                        & (id_ >= 0)
                        & (id_ < D)
                        & (ih >= 0)
                        & (ih < H)
                        & (iw >= 0)
                        & (iw < W)
                    )
                    gv = tl.load(
                        g_ptr
                        + n * gs0
                        + co * gs1
                        + od * gs2
                        + oh * gs3
                        + ow * gs4,
                        mask=valid,
                        other=0.0,
                    ).to(tl.float32)
                    xv = tl.load(
                        x_ptr
                        + n * xs0
                        + ci * xs1
                        + id_ * xs2
                        + ih * xs3
                        + iw * xs4,
                        mask=valid,
                        other=0.0,
                    ).to(tl.float32)
                    acc += gv * xv

    store_float(y_ptr, offs, acc, mask, KIND)


def conv_3d_backprop_filter(
    x: torch.Tensor,
    grad: torch.Tensor,
    strides: list,
    pads: list,
    dilations: list,
    groups: int = 1,
    filter_size: list = None,
) -> torch.Tensor:
    if filter_size is None:
        raise ValueError("filter_size is required (proto.yaml declares it as a required attr)")
    if x.dim() != 5 or grad.dim() != 5:
        raise ValueError("x and grad must be 5D tensors")
    N, CIN, D, H, W = x.shape
    GN, COUT, GDO, GDH, GDW = grad.shape
    if GN != N:
        raise ValueError("grad batch must match x batch")
    COUT_F, CIN_G, KD, KH, KW = (int(v) for v in filter_size)
    if COUT_F != COUT:
        raise ValueError("filter_size[0] must equal grad C_out")
    groups = int(groups)
    if CIN % groups or COUT % groups:
        raise ValueError("C_in and C_out must be divisible by groups")
    if CIN_G != CIN // groups:
        raise ValueError("filter_size[1] must equal C_in / groups")
    if x.dtype != grad.dtype:
        raise ValueError("x and grad dtypes must match")

    sd, sh, sw = (int(v) for v in strides)
    pd, ph, pw = int(pads[0]), int(pads[2]), int(pads[4])
    dd, dh, dw = (int(v) for v in dilations)

    out = torch.empty(
        (COUT, CIN_G, KD, KH, KW), dtype=x.dtype, device=x.device
    )
    total = COUT * CIN_G * KD * KH * KW
    if total:
        _conv3d_bp_filter_kernel[(triton.cdiv(total, _BLOCK),)](
            x,
            grad,
            out,
            N,
            CIN,
            D,
            H,
            W,
            COUT,
            CIN_G,
            COUT // groups,
            KD,
            KH,
            KW,
            GDO,
            GDH,
            GDW,
            sd,
            sh,
            sw,
            pd,
            ph,
            pw,
            dd,
            dh,
            dw,
            x.stride(0),
            x.stride(1),
            x.stride(2),
            x.stride(3),
            x.stride(4),
            grad.stride(0),
            grad.stride(1),
            grad.stride(2),
            grad.stride(3),
            grad.stride(4),
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
