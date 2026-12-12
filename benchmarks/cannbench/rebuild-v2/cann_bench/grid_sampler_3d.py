"""GridSampler3D: trilinear/nearest sampling of a 5D volume from a 3D grid.

PyTorch-compatible unnormalization, align_corners, and zeros/border/reflection
padding.  Indices follow grid_sample's channel ordering: the last grid dim is
(x, y, z) = (W, H, D).
"""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 128


@triton.jit
def _reflect(v, lo, span, size):
    # Mirrors PyTorch reflect_coordinates: reflect about [lo, lo+span] followed
    # by a clip to [0, size-1].
    span = tl.maximum(span, 1.0e-7)
    t = tl.abs(v - lo)
    flips = tl.floor(t / span)
    extra = t - flips * span
    odd = (flips.to(tl.int32) & 1) != 0
    r = tl.where(odd, span - extra + lo, extra + lo)
    return tl.minimum(tl.maximum(r, 0.0), size - 1.0)


@triton.jit
def _nearest_even(v):
    # std::nearbyint under the default round-to-nearest-even mode.
    f = tl.floor(v)
    frac = v - f
    fi = f.to(tl.int32)
    even = (fi & 1) == 0
    return tl.where(frac < 0.5, f, tl.where(frac > 0.5, f + 1.0, tl.where(even, f, f + 1.0)))


@triton.jit
def _grid_sampler_3d_kernel(
    x_ptr,
    g_ptr,
    y_ptr,
    N,
    C,
    DO,
    HO,
    WO,
    D,
    H,
    W,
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
    os0,
    os1,
    os2,
    os3,
    os4,
    NEAREST: tl.constexpr,
    PAD: tl.constexpr,
    ALIGN: tl.constexpr,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < N * C * DO * HO * WO
    ow = offs % WO
    rest = offs // WO
    oh = rest % HO
    rest = rest // HO
    od = rest % DO
    rest = rest // DO
    c = rest % C
    n = rest // C

    gbase = g_ptr + n * gs0 + od * gs1 + oh * gs2 + ow * gs3
    gx = tl.load(gbase, mask=mask, other=0.0).to(tl.float32)
    gy = tl.load(gbase + gs4, mask=mask, other=0.0).to(tl.float32)
    gz = tl.load(gbase + 2 * gs4, mask=mask, other=0.0).to(tl.float32)

    if ALIGN:
        ix = (gx + 1.0) * 0.5 * (W - 1)
        iy = (gy + 1.0) * 0.5 * (H - 1)
        iz = (gz + 1.0) * 0.5 * (D - 1)
    else:
        ix = ((gx + 1.0) * W - 1.0) * 0.5
        iy = ((gy + 1.0) * H - 1.0) * 0.5
        iz = ((gz + 1.0) * D - 1.0) * 0.5

    if PAD == 1:
        ix = tl.minimum(tl.maximum(ix, 0.0), W - 1.0)
        iy = tl.minimum(tl.maximum(iy, 0.0), H - 1.0)
        iz = tl.minimum(tl.maximum(iz, 0.0), D - 1.0)
    elif PAD == 2:
        if ALIGN:
            ix = _reflect(ix, 0.0, W - 1.0, W)
            iy = _reflect(iy, 0.0, H - 1.0, H)
            iz = _reflect(iz, 0.0, D - 1.0, D)
        else:
            ix = _reflect(ix, -0.5, W + 0.0, W)
            iy = _reflect(iy, -0.5, H + 0.0, H)
            iz = _reflect(iz, -0.5, D + 0.0, D)

    base = x_ptr + n * xs0 + c * xs1
    out_off = n * os0 + c * os1 + od * os2 + oh * os3 + ow * os4

    if NEAREST:
        xi = _nearest_even(ix)
        yi = _nearest_even(iy)
        zi = _nearest_even(iz)
        ok = mask & (xi >= 0) & (xi < W) & (yi >= 0) & (yi < H) & (zi >= 0) & (zi < D)
        v = tl.load(
            base + zi.to(tl.int32) * xs2 + yi.to(tl.int32) * xs3 + xi.to(tl.int32) * xs4,
            mask=ok,
            other=0.0,
        ).to(tl.float32)
        store_float(y_ptr, out_off, v, mask, KIND)
    else:
        x0 = tl.floor(ix)
        y0 = tl.floor(iy)
        z0 = tl.floor(iz)
        wx1 = ix - x0
        wy1 = iy - y0
        wz1 = iz - z0
        wx0 = 1.0 - wx1
        wy0 = 1.0 - wy1
        wz0 = 1.0 - wz1
        acc = tl.zeros((BLOCK,), dtype=tl.float32)
        for dz in range(0, 2):
            zc = z0 + dz
            zok = (zc >= 0) & (zc < D)
            wz = tl.where(dz == 0, wz0, wz1)
            for dy in range(0, 2):
                yc = y0 + dy
                yok = zok & (yc >= 0) & (yc < H)
                wy = tl.where(dy == 0, wy0, wy1)
                for dx in range(0, 2):
                    xc = x0 + dx
                    ok = mask & yok & (xc >= 0) & (xc < W)
                    wx = tl.where(dx == 0, wx0, wx1)
                    v = tl.load(
                        base
                        + zc.to(tl.int32) * xs2
                        + yc.to(tl.int32) * xs3
                        + xc.to(tl.int32) * xs4,
                        mask=ok,
                        other=0.0,
                    ).to(tl.float32)
                    acc += (wz * wy * wx) * v
        store_float(y_ptr, out_off, acc, mask, KIND)


def grid_sampler_3d(
    x: torch.Tensor,
    grid: torch.Tensor,
    interpolation_mode: str = "bilinear",
    padding_mode: str = "zeros",
    align_corners: bool = False,
) -> torch.Tensor:
    if x.dim() != 5:
        raise ValueError("x must be a 5D tensor [N,C,D,H,W]")
    if grid.dim() != 5 or grid.shape[-1] != 3:
        raise ValueError("grid must be [N,Do,Ho,Wo,3]")
    if grid.shape[0] != x.shape[0]:
        raise ValueError("grid batch must match x batch")
    if interpolation_mode not in ("bilinear", "nearest"):
        raise ValueError("interpolation_mode must be 'bilinear' or 'nearest'")
    if padding_mode not in ("zeros", "border", "reflection"):
        raise ValueError("padding_mode must be 'zeros', 'border' or 'reflection'")

    N, C, D, H, W = x.shape
    DO, HO, WO = int(grid.shape[1]), int(grid.shape[2]), int(grid.shape[3])
    if D <= 0 or H <= 0 or W <= 0:
        raise ValueError("x spatial dimensions must be positive")

    out = torch.empty((N, C, DO, HO, WO), dtype=x.dtype, device=x.device)
    n = N * C * DO * HO * WO
    if n:
        _grid_sampler_3d_kernel[(triton.cdiv(n, _BLOCK),)](
            x,
            grid,
            out,
            N,
            C,
            DO,
            HO,
            WO,
            D,
            H,
            W,
            x.stride(0),
            x.stride(1),
            x.stride(2),
            x.stride(3),
            x.stride(4),
            grid.stride(0),
            grid.stride(1),
            grid.stride(2),
            grid.stride(3),
            grid.stride(4),
            out.stride(0),
            out.stride(1),
            out.stride(2),
            out.stride(3),
            out.stride(4),
            NEAREST=interpolation_mode == "nearest",
            PAD={"zeros": 0, "border": 1, "reflection": 2}[padding_mode],
            ALIGN=bool(align_corners),
            KIND=float_kind(x.dtype),
            BLOCK=_BLOCK,
        )
    return out
