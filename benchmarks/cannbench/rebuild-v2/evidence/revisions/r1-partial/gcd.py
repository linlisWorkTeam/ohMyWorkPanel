import torch
import triton
import triton.language as tl

from ._r1_a_common import (
    block_for,
    broadcast_shapes,
    broadcast_strides,
    cvt_out,
    kind_of,
    linear_to_offset,
)

SUPPORTED = (torch.int16, torch.int32, torch.int64)
_BLOCK = 1024
_INT64_MIN = -9223372036854775808


@triton.jit
def _gcd_vec(x1, x2):
    a = tl.abs(x1)
    b = tl.abs(x2)
    for _ in tl.static_range(128):
        nz = b != 0
        divisor = tl.where(nz, b, 1)
        rem = a % divisor
        a = tl.where(nz, b, a)
        b = tl.where(nz, rem, b)
    return a


@triton.jit
def _gcd_kernel(
    x1_ptr,
    x2_ptr,
    y_ptr,
    n_out,
    out_dims,
    s1,
    s2,
    SPECIAL_MIN: tl.constexpr,
    OUT_KIND: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_out
    src1 = linear_to_offset(offsets, out_dims, s1, ND)
    src2 = linear_to_offset(offsets, out_dims, s2, ND)
    v1 = tl.load(x1_ptr + src1, mask=mask, other=0).to(tl.int64)
    v2 = tl.load(x2_ptr + src2, mask=mask, other=0).to(tl.int64)

    if SPECIAL_MIN:
        min_mask = (v1 == -9223372036854775808) | (v2 == -9223372036854775808)
        safe1 = tl.where(min_mask, 0, v1)
        safe2 = tl.where(min_mask, 0, v2)
        ordinary = _gcd_vec(safe1, safe2)
        other = tl.where(v1 == -9223372036854775808, v2, v1)
        safe_other = tl.where(other == -9223372036854775808, 0, other)
        lowest = safe_other & (-safe_other)
        boundary = tl.where(lowest == 0, -9223372036854775808, lowest)
        result = tl.where(min_mask, boundary, ordinary)
    else:
        result = _gcd_vec(v1, v2)

    tl.store(y_ptr + offsets, cvt_out(result, OUT_KIND), mask=mask)


def gcd(x1: torch.Tensor, x2: torch.Tensor) -> torch.Tensor:
    if not isinstance(x1, torch.Tensor) or not isinstance(x2, torch.Tensor):
        raise TypeError("x1 and x2 must be torch.Tensors")
    if x1.dtype not in SUPPORTED or x2.dtype not in SUPPORTED:
        raise TypeError(f"unsupported dtype {x1.dtype}/{x2.dtype}")
    if x1.dtype != x2.dtype:
        raise TypeError("x1 and x2 must have the same dtype")

    out_shape = broadcast_shapes(tuple(x1.shape), tuple(x2.shape))
    s1 = broadcast_strides(tuple(x1.shape), tuple(x1.stride()), out_shape)
    s2 = broadcast_strides(tuple(x2.shape), tuple(x2.stride()), out_shape)
    out = torch.empty(out_shape, dtype=x1.dtype, device=x1.device)
    n_out = out.numel()
    if n_out == 0:
        return out

    out_dims = tuple(reversed(out_shape))
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)
    _gcd_kernel[grid](
        x1,
        x2,
        out,
        n_out,
        out_dims,
        tuple(reversed(s1)),
        tuple(reversed(s2)),
        SPECIAL_MIN=x1.dtype == torch.int64,
        OUT_KIND=kind_of(x1.dtype),
        ND=len(out_shape),
        BLOCK=block,
    )
    return out
