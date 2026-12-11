import torch
import triton
import triton.language as tl

from ._r1_a_common import block_for, kind_of, normalize_dim

_BLOCK = 1024
_X_DTYPES = (
    torch.float16,
    torch.bfloat16,
    torch.float32,
    torch.int8,
    torch.int32,
    torch.int64,
)
_INDEX_DTYPES = (torch.int8, torch.int32, torch.int64)


@triton.jit
def _gather_kernel(
    x_ptr,
    idx_ptr,
    y_ptr,
    n_out,
    out_dims,
    x_strides,
    idx_strides,
    DIM_POS: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_out

    remaining = offsets
    idx_off = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(ND):
        coord = remaining % out_dims[d]
        remaining = remaining // out_dims[d]
        idx_off += coord * idx_strides[d]
    gathered = tl.load(idx_ptr + idx_off, mask=mask, other=0).to(tl.int64)

    remaining = offsets
    x_off = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(ND):
        coord = remaining % out_dims[d]
        remaining = remaining // out_dims[d]
        if d == DIM_POS:
            x_off += gathered * x_strides[d]
        else:
            x_off += coord * x_strides[d]

    value = tl.load(x_ptr + x_off, mask=mask)
    tl.store(y_ptr + offsets, value, mask=mask)


def gather(x: torch.Tensor, index: torch.Tensor, dim: int = 0) -> torch.Tensor:
    if not isinstance(x, torch.Tensor) or not isinstance(index, torch.Tensor):
        raise TypeError("x and index must be torch.Tensors")
    if x.dtype not in _X_DTYPES:
        raise TypeError(f"unsupported x dtype {x.dtype}")
    if index.dtype not in _INDEX_DTYPES:
        raise TypeError(f"unsupported index dtype {index.dtype}")
    if x.dim() != index.dim():
        raise ValueError("x and index must have the same rank")
    ndim = x.dim()
    if ndim == 0:
        raise ValueError("gather supports input ranks 1 through 8")
    axis = normalize_dim(dim, ndim)
    out_shape = tuple(index.shape)
    out = torch.empty(out_shape, dtype=x.dtype, device=x.device)
    n_out = out.numel()
    if n_out == 0:
        return out

    out_dims = tuple(reversed(out_shape))
    x_strides = tuple(reversed(x.stride()))
    idx_strides = tuple(reversed(index.stride()))
    dim_pos = ndim - 1 - axis
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)
    _gather_kernel[grid](
        x,
        index,
        out,
        n_out,
        out_dims,
        x_strides,
        idx_strides,
        DIM_POS=dim_pos,
        ND=ndim,
        BLOCK=block,
    )
    return out
