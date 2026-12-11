import torch
import triton
import triton.language as tl

from ._r1_a_common import block_for, kind_of

_BLOCK = 1024
_SUPPORTED = (
    torch.int8,
    torch.uint8,
    torch.int32,
    torch.int64,
    torch.float16,
    torch.float32,
    torch.bfloat16,
)


def _build_plan(shape, begin, end, strides, begin_mask, end_mask, ellipsis_mask,
                shrink_axis_mask, new_axis_mask):
    ndim = len(shape)
    begin = [int(v) for v in begin]
    end = [int(v) for v in end]
    strides = [int(v) for v in strides]

    ellipsis_pos = None
    for i in range(32):
        if ellipsis_mask & (1 << i):
            ellipsis_pos = i
            break

    num_params = len(begin)
    num_new_axis = sum(1 for i in range(num_params) if new_axis_mask & (1 << i))
    num_ellipsis_dims = 0
    if ellipsis_pos is not None:
        num_ellipsis_dims = ndim - (num_params - num_new_axis - 1)
        if num_ellipsis_dims < 0:
            num_ellipsis_dims = 0

    entries = []
    input_dim_idx = 0
    param_idx = 0
    while input_dim_idx < ndim or param_idx < num_params:
        if param_idx < num_params and (new_axis_mask & (1 << param_idx)):
            entries.append(("new",))
            param_idx += 1
            continue

        if ellipsis_pos is not None and param_idx == ellipsis_pos:
            for _ in range(num_ellipsis_dims):
                entries.append(("slice", input_dim_idx, 0, shape[input_dim_idx], 1))
                input_dim_idx += 1
            param_idx += 1
            continue

        if input_dim_idx < ndim and param_idx < num_params:
            dim_size = shape[input_dim_idx]
            b = begin[param_idx] if param_idx < len(begin) else 0
            e = end[param_idx] if param_idx < len(end) else dim_size
            s = strides[param_idx] if param_idx < len(strides) else 1
            if b < 0:
                b += dim_size
            if e < 0:
                e += dim_size
            if begin_mask & (1 << param_idx):
                b = 0 if s > 0 else dim_size - 1
            if end_mask & (1 << param_idx):
                e = dim_size if s > 0 else -1
            if shrink_axis_mask & (1 << param_idx):
                entries.append(("shrink", input_dim_idx, b))
            else:
                entries.append(("slice", input_dim_idx, b, e, s))
            input_dim_idx += 1
            param_idx += 1
        elif input_dim_idx < ndim:
            entries.append(("slice", input_dim_idx, 0, shape[input_dim_idx], 1))
            input_dim_idx += 1
        else:
            if param_idx < num_params and (new_axis_mask & (1 << param_idx)):
                entries.append(("new",))
            param_idx += 1
    return entries


def strided_slice(x: torch.Tensor, begin: list, end: list, strides: list,
                  begin_mask: int = 0, end_mask: int = 0, ellipsis_mask: int = 0,
                  shrink_axis_mask: int = 0, new_axis_mask: int = 0) -> torch.Tensor:
    if not isinstance(x, torch.Tensor):
        raise TypeError(f"x must be a torch.Tensor, got {type(x).__name__}")
    if x.dtype not in _SUPPORTED:
        raise TypeError(f"unsupported dtype {x.dtype}")
    shape = tuple(x.shape)
    x_strides = tuple(x.stride())
    entries = _build_plan(shape, begin, end, strides, int(begin_mask), int(end_mask),
                          int(ellipsis_mask), int(shrink_axis_mask), int(new_axis_mask))

    const_start = 0
    out_shape = []
    axis_step_stride = []
    for entry in entries:
        if entry[0] == "new":
            out_shape.append(1)
            axis_step_stride.append(0)
        elif entry[0] == "shrink":
            _, dim, pos = entry
            dim_size = shape[dim]
            if pos < 0:
                pos += dim_size
            const_start += pos * x_strides[dim]
        else:
            _, dim, b, e, s = entry
            start, stop, step = slice(b, e, s).indices(shape[dim])
            length = len(range(start, stop, step))
            const_start += start * x_strides[dim]
            out_shape.append(length)
            axis_step_stride.append(step * x_strides[dim])

    out = torch.empty(tuple(out_shape), dtype=x.dtype, device=x.device)
    n_out = out.numel()
    if n_out == 0:
        return out

    out_dims = tuple(reversed(out_shape))
    step_strides = tuple(reversed(axis_step_stride))
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)
    _strided_slice_kernel[grid](
        x,
        out,
        n_out,
        out_dims,
        step_strides,
        const_start,
        ND=len(out_shape),
        BLOCK=block,
    )
    return out


@triton.jit
def _strided_slice_kernel(
    x_ptr,
    y_ptr,
    n_out,
    out_dims,
    step_strides,
    const_start,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_out
    remaining = offsets
    src = tl.zeros((BLOCK,), dtype=tl.int64) + const_start
    for d in tl.static_range(ND):
        coord = remaining % out_dims[d]
        remaining = remaining // out_dims[d]
        src += coord * step_strides[d]
    value = tl.load(x_ptr + src, mask=mask)
    tl.store(y_ptr + offsets, value, mask=mask)
