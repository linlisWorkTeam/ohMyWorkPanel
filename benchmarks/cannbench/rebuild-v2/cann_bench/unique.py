import torch
import triton
import triton.language as tl

from ._r1_a_common import cvt_out, kind_of, linear_to_offset, next_pow2

SUPPORTED = (
    torch.bfloat16,
    torch.float16,
    torch.float32,
    torch.int8,
    torch.int32,
    torch.int64,
    torch.uint8,
)
_FLOAT = (torch.bfloat16, torch.float16, torch.float32)


@triton.jit
def _unique_flags_kernel(
    x_ptr,
    flag_ptr,
    n,
    dims,
    strides,
    FLOAT: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    xi = tl.load(x_ptr + linear_to_offset(offsets, dims, strides, ND), mask=mask, other=0)
    if FLOAT:
        xi = xi.to(tl.float32)
    else:
        xi = xi.to(tl.int64)
    found = tl.zeros((BLOCK,), dtype=tl.int1)
    j = 0
    while j < n:
        off_j = linear_to_offset(j, dims, strides, ND)
        xj = tl.load(x_ptr + off_j)
        if FLOAT:
            xj = xj.to(tl.float32)
        else:
            xj = xj.to(tl.int64)
        found = found | ((j < offsets) & (xj == xi))
        j += 1
    first = tl.where(found, 0, 1).to(tl.int32)
    tl.store(flag_ptr + offsets, first, mask=mask)


@triton.jit
def _unique_count_kernel(flag_ptr, out_ptr, n, BLOCK: tl.constexpr):
    total = tl.zeros((), dtype=tl.int32)
    num_blocks = tl.cdiv(n, BLOCK)
    b = 0
    while b < num_blocks:
        pos = b * BLOCK + tl.arange(0, BLOCK)
        mask = pos < n
        flags = tl.load(flag_ptr + pos, mask=mask, other=0).to(tl.int32)
        total += tl.sum(flags, axis=0)
        b += 1
    tl.store(out_ptr, total)


@triton.jit
def _unique_rank_kernel(
    x_ptr,
    flag_ptr,
    y_ptr,
    inv_ptr,
    n,
    dims,
    strides,
    WRITE_INV: tl.constexpr,
    FLOAT: tl.constexpr,
    OUT_KIND: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    xi = tl.load(x_ptr + linear_to_offset(offsets, dims, strides, ND), mask=mask, other=0)
    if FLOAT:
        xi = xi.to(tl.float32)
    else:
        xi = xi.to(tl.int64)
    less = tl.zeros((BLOCK,), dtype=tl.int64)
    j = 0
    while j < n:
        off_j = linear_to_offset(j, dims, strides, ND)
        xj = tl.load(x_ptr + off_j)
        fj = tl.load(flag_ptr + j).to(tl.int32)
        if FLOAT:
            xj = xj.to(tl.float32)
        else:
            xj = xj.to(tl.int64)
        cond = (fj != 0) & (xj < xi) & mask
        less += tl.where(cond, 1, 0).to(tl.int64)
        j += 1

    first_self = tl.load(flag_ptr + offsets, mask=mask, other=0)
    if WRITE_INV:
        tl.store(inv_ptr + offsets, less, mask=mask)
    tl.store(
        y_ptr + less,
        cvt_out(xi, OUT_KIND),
        mask=mask & (first_self != 0),
    )


def unique(x: torch.Tensor, return_inverse: bool = False):
    if not isinstance(x, torch.Tensor):
        raise TypeError("x must be a torch.Tensor")
    if x.dtype not in SUPPORTED:
        raise TypeError(f"unsupported dtype {x.dtype}")

    n = x.numel()
    dims = tuple(reversed(tuple(x.shape)))
    strides = tuple(reversed(x.stride()))
    ndim = x.dim()
    is_float = x.dtype in _FLOAT
    out_kind = kind_of(x.dtype)

    if n == 0:
        y = torch.empty(0, dtype=x.dtype, device=x.device)
        if return_inverse:
            return y, torch.empty(tuple(x.shape), dtype=torch.int64, device=x.device)
        return y

    block = min(1024, next_pow2(n))
    grid = (triton.cdiv(n, block),)
    flags = torch.empty(n, dtype=torch.int8, device=x.device)
    _unique_flags_kernel[grid](
        x,
        flags,
        n,
        dims,
        strides,
        FLOAT=is_float,
        ND=ndim,
        BLOCK=block,
    )

    count_buf = torch.empty(1, dtype=torch.int32, device=x.device)
    count_block = min(1024, next_pow2(n))
    _unique_count_kernel[(1,)](flags, count_buf, n, BLOCK=count_block)
    num_unique = int(count_buf.item())

    y = torch.empty(num_unique, dtype=x.dtype, device=x.device)
    if return_inverse:
        inverse = torch.empty(tuple(x.shape), dtype=torch.int64, device=x.device)
        inv_ptr = inverse
    else:
        inverse = None
        inv_ptr = y

    _unique_rank_kernel[grid](
        x,
        flags,
        y,
        inv_ptr,
        n,
        dims,
        strides,
        WRITE_INV=return_inverse,
        FLOAT=is_float,
        OUT_KIND=out_kind,
        ND=ndim,
        BLOCK=block,
    )
    if return_inverse:
        return y, inverse
    return y
