import torch
import triton
import triton.language as tl

from ._r1_a_common import cvt_out, kind_of, linear_to_offset, normalize_dim

SUPPORTED = (torch.float16, torch.bfloat16, torch.float32, torch.int32)
_CHUNK = 2048


@triton.jit
def _cummin_combine(a_val, a_idx, a_ok, b_val, b_idx, b_ok):
    a_nan = a_ok & (a_val != a_val)
    b_nan = b_ok & (b_val != b_val)
    both = a_ok & b_ok
    take_b = ((~a_ok) & b_ok) | (both & (b_nan | ((~a_nan) & ((~b_nan) & (b_val <= a_val)))))
    val = tl.where(take_b, b_val, a_val)
    idx = tl.where(take_b, b_idx, a_idx)
    return val, idx, a_ok | b_ok


@triton.jit
def _cummin_kernel(
    x_ptr,
    y_ptr,
    i_ptr,
    rows,
    d_len,
    row_dims,
    in_row_strides,
    out_row_strides,
    in_axis_stride,
    out_axis_stride,
    FLOAT: tl.constexpr,
    OUT_KIND: tl.constexpr,
    ND_ROW: tl.constexpr,
    NUM_BLOCKS: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    base = linear_to_offset(pid, row_dims, in_row_strides, ND_ROW)
    out_base = linear_to_offset(pid, row_dims, out_row_strides, ND_ROW)
    if FLOAT:
        run_val = tl.full((), float("inf"), dtype=tl.float32)
    else:
        run_val = tl.zeros((), dtype=tl.int64)
    run_idx = tl.zeros((), dtype=tl.int64)
    run_ok = tl.zeros((), dtype=tl.int1)

    for c in tl.static_range(NUM_BLOCKS):
        pos = c * BLOCK + tl.arange(0, BLOCK)
        valid = pos < d_len
        loaded = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0)
        if FLOAT:
            vals = loaded.to(tl.float32)
        else:
            vals = loaded.to(tl.int64)
        scan_val, scan_idx, scan_ok = tl.associative_scan(
            (vals, pos.to(tl.int64), valid), 0, _cummin_combine
        )
        out_val, out_idx, _ = _cummin_combine(run_val, run_idx, run_ok, scan_val, scan_idx, scan_ok)
        out_off = out_base + pos.to(tl.int64) * out_axis_stride
        tl.store(y_ptr + out_off, cvt_out(out_val, OUT_KIND), mask=valid)
        tl.store(i_ptr + out_off, out_idx, mask=valid)
        chunk_val, chunk_idx, chunk_ok = tl.reduce(
            (vals, pos.to(tl.int64), valid), 0, _cummin_combine
        )
        run_val, run_idx, run_ok = _cummin_combine(run_val, run_idx, run_ok, chunk_val, chunk_idx, chunk_ok)


def cummin(input: torch.Tensor, dim: int):
    if not isinstance(input, torch.Tensor):
        raise TypeError(f"input must be a torch.Tensor, got {type(input).__name__}")
    if input.dtype not in SUPPORTED:
        raise TypeError(f"unsupported dtype {input.dtype}")
    ndim = input.dim()
    if ndim == 0:
        raise ValueError("cummin requires rank >= 1")
    axis = normalize_dim(dim, ndim)
    shape = tuple(input.shape)
    strides = tuple(input.stride())
    d_len = shape[axis]
    values = torch.empty(shape, dtype=input.dtype, device=input.device)
    indices = torch.empty(shape, dtype=torch.int64, device=input.device)
    rows = values.numel() // d_len if d_len else 0
    if rows == 0 or d_len == 0:
        return values, indices

    row_dims = tuple(reversed([s for i, s in enumerate(shape) if i != axis]))
    in_row_strides = tuple(reversed([strides[i] for i in range(ndim) if i != axis]))
    from ._r1_a_common import shape_strides
    out_shape_strides = shape_strides(shape)
    out_row_strides = tuple(reversed([out_shape_strides[i] for i in range(ndim) if i != axis]))
    block = min(_CHUNK, 1 << max(0, (d_len - 1).bit_length()))
    num_blocks = (d_len + block - 1) // block
    kind = kind_of(input.dtype)
    _cummin_kernel[(rows,)](
        input,
        values,
        indices,
        rows,
        d_len,
        row_dims,
        in_row_strides,
        out_row_strides,
        strides[axis],
        out_shape_strides[axis],
        FLOAT=input.dtype in (torch.float16, torch.bfloat16, torch.float32),
        OUT_KIND=kind,
        ND_ROW=len(row_dims),
        NUM_BLOCKS=num_blocks,
        BLOCK=block,
    )
    return values, indices
