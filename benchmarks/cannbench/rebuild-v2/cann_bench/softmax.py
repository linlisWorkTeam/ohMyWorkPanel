import torch
import triton
import triton.language as tl

from ._r1_a_common import cvt_out, kind_of, linear_to_offset, normalize_dim, shape_strides

SUPPORTED = (torch.float16, torch.bfloat16, torch.float32)
_CHUNK = 2048


@triton.jit
def _scalar_softmax_kernel(x_ptr, y_ptr, OUT_KIND: tl.constexpr):
    v = tl.load(x_ptr).to(tl.float32)
    finite = (v == v) & (tl.abs(v) != float("inf"))
    result = tl.where(finite, 1.0, float("nan"))
    tl.store(y_ptr, cvt_out(result, OUT_KIND))


@triton.jit
def _softmax_kernel(
    x_ptr,
    y_ptr,
    d_len,
    row_dims,
    in_row_strides,
    out_row_strides,
    in_axis_stride,
    out_axis_stride,
    OUT_KIND: tl.constexpr,
    ND_ROW: tl.constexpr,
    NUM_BLOCKS: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    base = linear_to_offset(pid, row_dims, in_row_strides, ND_ROW)
    out_base = linear_to_offset(pid, row_dims, out_row_strides, ND_ROW)

    run_max = tl.full((), float("-inf"), dtype=tl.float32)
    for c in tl.static_range(NUM_BLOCKS):
        pos = c * BLOCK + tl.arange(0, BLOCK)
        valid = pos < d_len
        vals = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0.0).to(tl.float32)
        chunk_max = tl.max(tl.where(valid, vals, float("-inf")), axis=0)
        run_max = tl.maximum(run_max, chunk_max)

    run_sum = tl.zeros((), dtype=tl.float32)
    for c in tl.static_range(NUM_BLOCKS):
        pos = c * BLOCK + tl.arange(0, BLOCK)
        valid = pos < d_len
        vals = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0.0).to(tl.float32)
        chunk_sum = tl.sum(tl.where(valid, tl.exp(vals - run_max), 0.0), axis=0)
        run_sum += chunk_sum

    denom = 1.0 / run_sum
    for c in tl.static_range(NUM_BLOCKS):
        pos = c * BLOCK + tl.arange(0, BLOCK)
        valid = pos < d_len
        vals = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0.0).to(tl.float32)
        result = tl.exp(vals - run_max) * denom
        out_off = out_base + pos.to(tl.int64) * out_axis_stride
        tl.store(y_ptr + out_off, cvt_out(result, OUT_KIND), mask=valid)


def softmax(x: torch.Tensor, dim: int = -1) -> torch.Tensor:
    if not isinstance(x, torch.Tensor):
        raise TypeError(f"x must be a torch.Tensor, got {type(x).__name__}")
    if x.dtype not in SUPPORTED:
        raise TypeError(f"unsupported dtype {x.dtype}")
    ndim = x.dim()
    if ndim == 0:
        if dim not in (0, -1):
            raise IndexError(
                f"Dimension out of range (expected to be in range of [-1, 0], but got {dim})"
            )
        out = torch.empty((), dtype=x.dtype, device=x.device)
        _scalar_softmax_kernel[(1,)](x, out, OUT_KIND=kind_of(x.dtype))
        return out
    axis = normalize_dim(dim, ndim)
    shape = tuple(x.shape)
    strides = tuple(x.stride())
    d_len = shape[axis]
    out = torch.empty(shape, dtype=x.dtype, device=x.device)
    rows = out.numel() // d_len if d_len else 0
    if rows == 0 or d_len == 0:
        return out

    row_dims = tuple(reversed([s for i, s in enumerate(shape) if i != axis]))
    in_row_strides = tuple(reversed([strides[i] for i in range(ndim) if i != axis]))
    out_s = shape_strides(shape)
    out_row_strides = tuple(reversed([out_s[i] for i in range(ndim) if i != axis]))
    block = min(_CHUNK, 1 << max(0, (d_len - 1).bit_length()))
    num_blocks = (d_len + block - 1) // block
    _softmax_kernel[(rows,)](
        x,
        out,
        d_len,
        row_dims,
        in_row_strides,
        out_row_strides,
        strides[axis],
        out_s[axis],
        OUT_KIND=kind_of(x.dtype),
        ND_ROW=len(row_dims),
        NUM_BLOCKS=num_blocks,
        BLOCK=block,
    )
    return out
