"""ROIAlign: bilinear ROI pooling matching the torchvision/npu_roi_align contract.

boxes is [N, 5]: (batch_idx, x0, y0, x1, y1).  Coordinates are scaled by
spatial_scale and shifted by 0.5 when aligned=True.  `sampling_ratio <= 0`
selects the adaptive ceil(roi_size / output_size) grid, exactly like the
torchvision reference.
"""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 128


@triton.jit
def _roi_align_kernel(
    x_ptr,
    b_ptr,
    y_ptr,
    R,
    C,
    H,
    W,
    OH,
    OW,
    xs0,
    xs1,
    xs2,
    xs3,
    bs0,
    bs1,
    SCALE,
    OFFSET,
    SAMPLING: tl.constexpr,
    GH_MAX: tl.constexpr,
    GW_MAX: tl.constexpr,
    ALIGNED: tl.constexpr,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    r = tl.program_id(0)
    pid = tl.program_id(1)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < C * OH * OW

    bids = tl.load(b_ptr + r * bs0).to(tl.int32)
    sx0 = tl.load(b_ptr + r * bs0 + bs1).to(tl.float32) * SCALE - OFFSET
    sy0 = tl.load(b_ptr + r * bs0 + 2 * bs1).to(tl.float32) * SCALE - OFFSET
    sx1 = tl.load(b_ptr + r * bs0 + 3 * bs1).to(tl.float32) * SCALE - OFFSET
    sy1 = tl.load(b_ptr + r * bs0 + 4 * bs1).to(tl.float32) * SCALE - OFFSET

    roi_w = sx1 - sx0
    roi_h = sy1 - sy0
    if not ALIGNED:
        roi_w = tl.maximum(roi_w, 1.0)
        roi_h = tl.maximum(roi_h, 1.0)

    bin_w = roi_w / OW
    bin_h = roi_h / OH

    if SAMPLING > 0:
        gh = SAMPLING
        gw = SAMPLING
    else:
        gh = tl.ceil(roi_h / OH).to(tl.int32)
        gw = tl.ceil(roi_w / OW).to(tl.int32)
    count = (gh * gw).to(tl.float32)

    pw = offs % OW
    rest = offs // OW
    ph = rest % OH
    c = rest // OH

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    for iy in range(0, GH_MAX):
        yy = sy0 + ph.to(tl.float32) * bin_h + (iy + 0.5) * bin_h / gh
        yin = (yy >= -1.0) & (yy <= H) & (iy < gh) & mask
        y = tl.minimum(tl.maximum(yy, 0.0), H - 1.0)
        y_low = y.to(tl.int32)
        y_high = tl.minimum(y_low + 1, H - 1)
        y_low = tl.minimum(y_low, H - 1)
        ly = y - y_low.to(tl.float32)
        hy = 1.0 - ly
        for ix in range(0, GW_MAX):
            xx = sx0 + pw.to(tl.float32) * bin_w + (ix + 0.5) * bin_w / gw
            xin = (xx >= -1.0) & (xx <= W) & (ix < gw) & yin
            x = tl.minimum(tl.maximum(xx, 0.0), W - 1.0)
            x_low = x.to(tl.int32)
            x_high = tl.minimum(x_low + 1, W - 1)
            x_low = tl.minimum(x_low, W - 1)
            lx = x - x_low.to(tl.float32)
            hx = 1.0 - lx

            off = bids * xs0 + c * xs1
            v1 = tl.load(x_ptr + off + y_low * xs2 + x_low * xs3, mask=xin, other=0.0).to(tl.float32)
            v2 = tl.load(x_ptr + off + y_low * xs2 + x_high * xs3, mask=xin, other=0.0).to(tl.float32)
            v3 = tl.load(x_ptr + off + y_high * xs2 + x_low * xs3, mask=xin, other=0.0).to(tl.float32)
            v4 = tl.load(x_ptr + off + y_high * xs2 + x_high * xs3, mask=xin, other=0.0).to(tl.float32)
            acc += hy * hx * v1 + hy * lx * v2 + ly * hx * v3 + ly * lx * v4

    acc = acc / count
    out_off = (r * C + c) * OH * OW + ph * OW + pw
    store_float(y_ptr, out_off, acc, mask, KIND)


def roi_align(
    x: torch.Tensor,
    boxes: torch.Tensor,
    outputHeight: int,
    outputWidth: int,
    spatial_scale: float,
    sampling_ratio: int = -1,
    aligned: bool = False,
) -> torch.Tensor:
    if x.dim() != 4:
        raise ValueError("x must be [B,C,H,W]")
    if boxes.dim() != 2 or boxes.shape[1] != 5:
        raise ValueError("boxes must be [N,5]")
    B, C, H, W = x.shape
    OH, OW = int(outputHeight), int(outputWidth)
    if OH <= 0 or OW <= 0:
        raise ValueError("outputHeight/outputWidth must be positive")
    if H <= 0 or W <= 0:
        raise ValueError("x spatial dimensions must be positive")
    R = boxes.shape[0]

    out = torch.empty((R, C, OH, OW), dtype=x.dtype, device=x.device)
    n = R * C * OH * OW
    if n:
        _roi_align_kernel[(R, triton.cdiv(C * OH * OW, _BLOCK))](
            x,
            boxes,
            out,
            R,
            C,
            H,
            W,
            OH,
            OW,
            x.stride(0),
            x.stride(1),
            x.stride(2),
            x.stride(3),
            boxes.stride(0),
            boxes.stride(1),
            float(spatial_scale),
            0.5 if aligned else 0.0,
            SAMPLING=int(sampling_ratio),
            GH_MAX=(int(sampling_ratio) if int(sampling_ratio) > 0 else H),
            GW_MAX=(int(sampling_ratio) if int(sampling_ratio) > 0 else W),
            ALIGNED=bool(aligned),
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
