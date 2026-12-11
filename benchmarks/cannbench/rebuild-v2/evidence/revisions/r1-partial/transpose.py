import torch
import triton
import triton.language as tl

from ._r1_a_common import block_for, kind_of

_BLOCK = 1024


@triton.jit
def _transpose_kernel(
    x_ptr,
    y_ptr,
    n_out,
    out_dims,
    src_strides,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_out
    remaining = offsets
    src = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(ND):
        coord = remaining % out_dims[d]
        remaining = remaining // out_dims[d]
        src += coord * src_strides[d]
    value = tl.load(x_ptr + src, mask=mask)
    tl.store(y_ptr + offsets, value, mask=mask)


def transpose(x: torch.Tensor, perm: list) -> torch.Tensor:
    if not isinstance(x, torch.Tensor):
        raise TypeError(f"x must be a torch.Tensor, got {type(x).__name__}")
    kind_of(x.dtype)
    ndim = x.dim()
    perm = [int(p) for p in perm]
    if sorted(perm) != list(range(ndim)):
        raise ValueError(f"perm {perm} is not a permutation of rank {ndim}")
    out_shape = tuple(x.shape[p] for p in perm)
    out = torch.empty(out_shape, dtype=x.dtype, device=x.device)
    n_out = out.numel()
    if n_out == 0:
        return out

    out_dims = tuple(reversed(out_shape))
    src_strides = tuple(x.stride(p) for p in reversed(perm))
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)
    _transpose_kernel[grid](
        x,
        out,
        n_out,
        out_dims,
        src_strides,
        ND=ndim,
        BLOCK=block,
    )
    return out
