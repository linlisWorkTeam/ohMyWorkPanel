import torch
import triton
import triton.language as tl

from ._r1_a_common import cvt_out, kind_of, linear_to_offset, make_contig_strides, normalize_dim, next_pow2, shape_strides

SUPPORTED = (
    torch.int8,
    torch.uint8,
    torch.int32,
    torch.int64,
    torch.float16,
    torch.float32,
    torch.bfloat16,
)
_FLOAT = (torch.float16, torch.float32, torch.bfloat16)


@triton.jit
def _topk_kernel(
    x_ptr,
    y_ptr,
    i_ptr,
    d_len,
    k,
    row_dims,
    in_row_strides,
    out_row_strides,
    in_axis_stride,
    out_axis_stride,
    LARGEST: tl.constexpr,
    FLOAT: tl.constexpr,
    OUT_KIND: tl.constexpr,
    ND_ROW: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    base = linear_to_offset(pid, row_dims, in_row_strides, ND_ROW)
    out_base = linear_to_offset(pid, row_dims, out_row_strides, ND_ROW)

    pos = tl.arange(0, BLOCK)
    valid = pos < d_len
    raw = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0)
    if FLOAT:
        keys = raw.to(tl.float32)
        sentinel = float("-inf") if LARGEST else float("inf")
        keys = tl.where(valid, keys, sentinel)
        nan_mask = valid & (keys != keys)
        keys = tl.where(nan_mask, float("inf"), keys)
    else:
        keys = raw.to(tl.int64)
        sentinel = -9223372036854775808 if LARGEST else 9223372036854775807
        keys = tl.where(valid, keys, sentinel)

    used = ~valid
    j = 0
    while j < k:
        if LARGEST:
            masked = tl.where(used, float("-inf"), keys) if FLOAT else tl.where(used, -9223372036854775808, keys)
            best = tl.max(masked, axis=0)
            chosen = tl.min(tl.where(masked == best, pos, BLOCK), axis=0)
        else:
            masked = tl.where(used, float("inf"), keys) if FLOAT else tl.where(used, 9223372036854775807, keys)
            best = tl.min(masked, axis=0)
            chosen = tl.min(tl.where(masked == best, pos, BLOCK), axis=0)
        best_raw = tl.load(x_ptr + base + chosen.to(tl.int64) * in_axis_stride)
        off = out_base + j * out_axis_stride
        if FLOAT:
            tl.store(y_ptr + off, cvt_out(best_raw.to(tl.float32), OUT_KIND))
        else:
            tl.store(y_ptr + off, cvt_out(best_raw.to(tl.int64), OUT_KIND))
        tl.store(i_ptr + off, chosen.to(tl.int64))
        used = used | (pos == chosen)
        j += 1


def top_k(x: torch.Tensor, k: int, dim: int, largest: bool = True):
    if not isinstance(x, torch.Tensor):
        raise TypeError("x must be a torch.Tensor")
    if x.dtype not in SUPPORTED:
        raise TypeError(f"unsupported dtype {x.dtype}")
    if x.dim() < 1:
        raise ValueError("top_k requires rank >= 1")
    axis = normalize_dim(dim, x.dim())
    d_len = x.shape[axis]
    k = int(k)
    if not (1 <= k <= d_len):
        raise ValueError(f"k={k} out of range for dim size {d_len}")

    shape = tuple(x.shape)
    out_shape = tuple(k if i == axis else s for i, s in enumerate(shape))
    y = torch.empty(out_shape, dtype=x.dtype, device=x.device)
    idx = torch.empty(out_shape, dtype=torch.int64, device=x.device)
    rows = x.numel() // d_len
    if rows == 0:
        return y, idx

    row_dims = tuple(reversed([s for i, s in enumerate(shape) if i != axis]))
    in_row_strides = tuple(reversed([x.stride(i) for i in range(x.dim()) if i != axis]))
    out_contig = shape_strides(out_shape)
    out_row_strides = tuple(reversed([out_contig[i] for i in range(x.dim()) if i != axis]))
    block = next_pow2(d_len)
    _topk_kernel[(rows,)](
        x,
        y,
        idx,
        d_len,
        k,
        row_dims,
        in_row_strides,
        out_row_strides,
        x.stride(axis),
        out_contig[axis],
        LARGEST=largest,
        FLOAT=x.dtype in _FLOAT,
        OUT_KIND=kind_of(x.dtype),
        ND_ROW=len(row_dims),
        BLOCK=block,
    )
    return y, idx
