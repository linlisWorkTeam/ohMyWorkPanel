"""ImageResizeNormalize: bilinear resize (NCHW) then per-channel normalize."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 256


@triton.jit
def _image_resize_normalize_kernel(
    x_ptr,
    mean_ptr,
    std_ptr,
    y_ptr,
    B,
    C,
    H,
    W,
    OH,
    OW,
    xs0,
    xs1,
    xs2,
    xs3,
    ms0,
    ss0,
    ALIGN_CORNERS: tl.constexpr,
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

    foh = oh.to(tl.float32)
    fow = ow.to(tl.float32)
    if ALIGN_CORNERS:
        rh = tl.where(OH > 1, foh * (H - 1) / tl.maximum(OH - 1, 1), 0.0)
        rw = tl.where(OW > 1, fow * (W - 1) / tl.maximum(OW - 1, 1), 0.0)
    else:
        rh = (foh + 0.5) * H / OH - 0.5
        rw = (fow + 0.5) * W / OW - 0.5
        rh = tl.maximum(rh, 0.0)
        rw = tl.maximum(rw, 0.0)

    h0 = rh.to(tl.int32)
    w0 = rw.to(tl.int32)
    h1 = tl.where(h0 < H - 1, h0 + 1, H - 1)
    w1 = tl.where(w0 < W - 1, w0 + 1, W - 1)
    h0 = tl.minimum(h0, H - 1)
    w0 = tl.minimum(w0, W - 1)
    lh1 = rh - h0.to(tl.float32)
    lh0 = 1.0 - lh1
    lw1 = rw - w0.to(tl.float32)
    lw0 = 1.0 - lw1

    base = b * xs0 + c * xs1
    v00 = tl.load(x_ptr + base + h0 * xs2 + w0 * xs3, mask=mask, other=0.0).to(tl.float32)
    v01 = tl.load(x_ptr + base + h0 * xs2 + w1 * xs3, mask=mask, other=0.0).to(tl.float32)
    v10 = tl.load(x_ptr + base + h1 * xs2 + w0 * xs3, mask=mask, other=0.0).to(tl.float32)
    v11 = tl.load(x_ptr + base + h1 * xs2 + w1 * xs3, mask=mask, other=0.0).to(tl.float32)

    top = lw0 * v00 + lw1 * v01
    bot = lw0 * v10 + lw1 * v11
    val = lh0 * top + lh1 * bot

    mean = tl.load(mean_ptr + c * ms0, mask=mask, other=0.0).to(tl.float32)
    std = tl.load(std_ptr + c * ss0, mask=mask, other=1.0).to(tl.float32)
    val = (val - mean) / std
    store_float(y_ptr, offs, val, mask, KIND)


def image_resize_normalize(
    x: torch.Tensor,
    mean: torch.Tensor,
    std: torch.Tensor,
    out_h: int = 224,
    out_w: int = 224,
    align_corners: bool = False,
) -> torch.Tensor:
    if x.dim() != 4:
        raise ValueError("x must be [B,C,H,W]")
    out_h = int(out_h)
    out_w = int(out_w)
    if out_h <= 0 or out_w <= 0:
        raise ValueError("out_h/out_w must be positive")
    B, C, H, W = x.shape
    if tuple(mean.shape) != (C,) or tuple(std.shape) != (C,):
        raise ValueError("mean/std must be [C]")
    if H <= 0 or W <= 0:
        raise ValueError("x spatial dimensions must be positive")

    out = torch.empty((B, C, out_h, out_w), dtype=x.dtype, device=x.device)
    n = B * C * out_h * out_w
    if n:
        _image_resize_normalize_kernel[(triton.cdiv(n, _BLOCK),)](
            x,
            mean,
            std,
            out,
            B,
            C,
            H,
            W,
            out_h,
            out_w,
            x.stride(0),
            x.stride(1),
            x.stride(2),
            x.stride(3),
            mean.stride(0),
            std.stride(0),
            ALIGN_CORNERS=bool(align_corners),
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
