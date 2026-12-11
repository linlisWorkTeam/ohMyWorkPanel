import torch
import triton
import triton.language as tl

from ._r1_a_common import (
    KIND_BF16,
    KIND_FP16,
    KIND_FP32,
    linear_to_offset,
    normalize_dim,
)

SUPPORTED = (
    torch.float16,
    torch.bfloat16,
    torch.float32,
    torch.int32,
    torch.int64,
)

_CHUNK = 2048


@triton.jit
def _argmax_combine(a_val, a_idx, b_val, b_idx):
    a_nan = a_val != a_val
    b_nan = b_val != b_val
    pick_b = (~a_nan) & (b_nan | (b_val > a_val))
    val = tl.where(a_nan, a_val, tl.where(b_nan, b_val, tl.where(b_val > a_val, b_val, a_val)))
    idx = tl.where(pick_b, b_idx, a_idx)
    return val, idx


@triton.jit
def _scalar_index_kernel(out_ptr):
    tl.store(out_ptr, tl.full((), 0, tl.int64))


@triton.jit
def _arg_max_kernel(
    x_ptr,
    out_ptr,
    rows,
    d_len,
    row_dims,
    row_strides,
    axis_stride,
    FLOAT: tl.constexpr,
    ND_ROW: tl.constexpr,
    NUM_BLOCKS: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    if pid < rows:
        base = linear_to_offset(pid, row_dims, row_strides, ND_ROW)
        if FLOAT:
            best_val = tl.full((), float("-inf"), dtype=tl.float32)
        else:
            best_val = tl.full((), -9223372036854775808, dtype=tl.int64)
        best_idx = tl.zeros((), dtype=tl.int64)
        for c in tl.static_range(NUM_BLOCKS):
            pos = c * BLOCK + tl.arange(0, BLOCK)
            valid = pos < d_len
            loaded = tl.load(x_ptr + base + pos.to(tl.int64) * axis_stride, mask=valid, other=0)
            if FLOAT:
                vals = tl.where(valid, loaded.to(tl.float32), float("-inf"))
            else:
                vals = tl.where(valid, loaded.to(tl.int64), -9223372036854775808)
            chunk_val, chunk_idx = tl.reduce(
                (vals, pos.to(tl.int64)), 0, _argmax_combine
            )
            best_val, best_idx = _argmax_combine(best_val, best_idx, chunk_val, chunk_idx)
        tl.store(out_ptr + pid, best_idx)


def arg_max(input: torch.Tensor, dim: int, keepdim: bool = False) -> torch.Tensor:
    if not isinstance(input, torch.Tensor):
        raise TypeError(f"input must be a torch.Tensor, got {type(input).__name__}")
    if input.dtype not in SUPPORTED:
        raise TypeError(f"unsupported dtype {input.dtype}")
    ndim = input.dim()
    if ndim == 0:
        if dim not in (0, -1):
            raise IndexError(
                f"Dimension out of range (expected to be in range of [-1, 0], but got {dim})"
            )
        out = torch.empty((), dtype=torch.int64, device=input.device)
        _scalar_index_kernel[(1,)](out)
        return out
    axis = normalize_dim(dim, ndim)
    shape = tuple(input.shape)
    strides = tuple(input.stride())
    d_len = shape[axis]

    if keepdim:
        out_shape = tuple(1 if i == axis else s for i, s in enumerate(shape))
    else:
        out_shape = tuple(s for i, s in enumerate(shape) if i != axis)
    out = torch.empty(out_shape, dtype=torch.int64, device=input.device)
    rows = out.numel()
    if rows == 0 or d_len == 0:
        return out

    row_dims = tuple(reversed([s for i, s in enumerate(shape) if i != axis]))
    row_strides = tuple(reversed([strides[i] for i in range(ndim) if i != axis]))
    block = min(_CHUNK, 1 << max(0, (d_len - 1).bit_length()))
    block = block if block > 0 else 1
    num_blocks = (d_len + block - 1) // block
    is_float = input.dtype in (torch.float16, torch.bfloat16, torch.float32)
    _arg_max_kernel[(rows,)](
        input,
        out,
        rows,
        d_len,
        row_dims,
        row_strides,
        strides[axis],
        FLOAT=is_float,
        ND_ROW=len(row_dims),
        NUM_BLOCKS=num_blocks,
        BLOCK=block,
    )
    return out
