"""Dilation2D: NHWC/NCHW morphological dilation (max over x + filter)."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 256
_NEG_INF = float("-inf")


@triton.jit
def _dilation2d_kernel(
    x_ptr,
    f_ptr,
    y_ptr,
    B,
    C,
    H,
    W,
    OH,
    OW,
    xb,
    xc,
    xh,
    xw,
    fh,
    fw,
    fc,
    KH: tl.constexpr,
    KW: tl.constexpr,
    SH,
    SW,
    RH,
    RW,
    PT,
    PL,
    os0,
    os1,
    os2,
    os3,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < B * C * OH * OW
    ow = offs % OW
    rest = offs // OW
    oh = rest % OH
    rest = rest // OH
    c = rest % C
    b = rest // C

    acc = tl.full((BLOCK,), _NEG_INF, dtype=tl.float32)
    for kh in range(0, KH):
        ih = oh * SH - PT + kh * RH
        hv = (ih >= 0) & (ih < H)
        for kw in range(0, KW):
            iw = ow * SW - PL + kw * RW
            valid = mask & hv & (iw >= 0) & (iw < W)
            xv = tl.load(
                x_ptr + b * xb + c * xc + ih * xh + iw * xw,
                mask=valid,
                other=0.0,
            ).to(tl.float32)
            fv = tl.load(f_ptr + kh * fh + kw * fw + c * fc, mask=mask, other=0.0).to(
                tl.float32
            )
            cand = xv + fv
            acc = tl.where(valid, tl.maximum(acc, cand), acc)

    store_float(y_ptr, b * os0 + c * os1 + oh * os2 + ow * os3, acc, mask, KIND)


def dilation_2d(
    x: torch.Tensor,
    filter: torch.Tensor,
    strides: list,
    rates: list,
    padding_mode: str = "SAME",
    pads: list = [0, 0, 0, 0],
    ceil_mode: bool = False,
    data_format: str = "NHWC",
) -> torch.Tensor:
    if x.dim() != 4 or filter.dim() != 3:
        raise ValueError("x must be 4D and filter must be 3D")
    if data_format not in ("NHWC", "NCHW"):
        raise ValueError("data_format must be 'NHWC' or 'NCHW'")
    if len(strides) != 4 or len(rates) != 4:
        raise ValueError("strides/rates must have 4 entries")

    if data_format == "NHWC":
        B, H, W, C = x.shape
        KH, KW, FC = filter.shape
        if FC != C:
            raise ValueError("filter last dim must equal x channels")
        xb, xh, xw, xc = x.stride(0), x.stride(1), x.stride(2), x.stride(3)
        fh, fw, fc = filter.stride(0), filter.stride(1), filter.stride(2)
        out_shape = None
    else:
        B, C, H, W = x.shape
        FC, KH, KW = filter.shape
        if FC != C:
            raise ValueError("filter first dim must equal x channels")
        xb, xc, xh, xw = x.stride(0), x.stride(1), x.stride(2), x.stride(3)
        fc, fh, fw = filter.stride(0), filter.stride(1), filter.stride(2)
        out_shape = None

    if H <= 0 or W <= 0:
        raise ValueError("x spatial dimensions must be positive")
    sh, sw = int(strides[1]), int(strides[2])
    rh, rw = int(rates[1]), int(rates[2])
    if sh <= 0 or sw <= 0 or rh <= 0 or rw <= 0:
        raise ValueError("strides and rates must be positive")

    eff_h = (KH - 1) * rh + 1
    eff_w = (KW - 1) * rw + 1
    pads = list(pads) if pads is not None else [0, 0, 0, 0]
    if len(pads) != 4:
        raise ValueError("pads must have 4 entries")

    mode = padding_mode
    pt = pb = pl = pr = 0
    if mode == "SAME":
        # Golden: SAME output is ceil(in/stride) and pads are derived, ignoring
        # the explicit pads and ceil_mode attributes.
        OH = (H + sh - 1) // sh
        OW = (W + sw - 1) // sw
        pad_h = max((OH - 1) * sh + eff_h - H, 0)
        pad_w = max((OW - 1) * sw + eff_w - W, 0)
        pt = pad_h // 2
        pb = pad_h - pt
        pl = pad_w // 2
        pr = pad_w - pl
    elif mode == "VALID":
        pt, pb, pl, pr = (pads[0], pads[1], pads[2], pads[3]) if sum(pads) > 0 else (0, 0, 0, 0)
        # Golden uses the *unpadded* extent here even when explicit pads are set.
        OH = (H - eff_h + sh) // sh
        OW = (W - eff_w + sw) // sw
    else:
        pt, pb, pl, pr = (pads[0], pads[1], pads[2], pads[3]) if sum(pads) > 0 else (0, 0, 0, 0)
        hp = H + pt + pb
        wp = W + pl + pr
        OH = (hp - eff_h + sh) // sh
        OW = (wp - eff_w + sw) // sw
        if ceil_mode:
            OH = (hp - eff_h + sh - 1) // sh + 1
            OW = (wp - eff_w + sw - 1) // sw + 1
    if OH <= 0 or OW <= 0:
        raise ValueError("computed output size must be positive")

    if data_format == "NHWC":
        out = torch.empty((B, OH, OW, C), dtype=x.dtype, device=x.device)
        os0, os2, os3, os1 = out.stride(0), out.stride(1), out.stride(2), out.stride(3)
    else:
        out = torch.empty((B, C, OH, OW), dtype=x.dtype, device=x.device)
        os0, os1, os2, os3 = out.stride(0), out.stride(1), out.stride(2), out.stride(3)

    n = B * C * OH * OW
    if n:
        _dilation2d_kernel[(triton.cdiv(n, _BLOCK),)](
            x,
            filter,
            out,
            B,
            C,
            H,
            W,
            OH,
            OW,
            xb,
            xc,
            xh,
            xw,
            fh,
            fw,
            fc,
            KH=KH,
            KW=KW,
            SH=sh,
            SW=sw,
            RH=rh,
            RW=rw,
            PT=pt,
            PL=pl,
            os0=os0,
            os1=os1,
            os2=os2,
            os3=os3,
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
