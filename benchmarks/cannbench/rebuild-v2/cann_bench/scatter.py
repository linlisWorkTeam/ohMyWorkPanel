import torch
import triton
import triton.language as tl

from ._r1_a_common import (
    block_for,
    cvt_out,
    kind_of,
    linear_to_offset,
    make_contig_strides,
    normalize_dim,
    shape_strides,
)

_BLOCK = 1024
_SUPPORTED_DATA = (
    torch.float16,
    torch.float32,
    torch.bfloat16,
    torch.int32,
    torch.int64,
)
_SUPPORTED_INDEX = (torch.int32, torch.int64)
_REDUCE_OPS = {
    None: 0,
    "update": 0,
    "add": 1,
    "amin": 2,
    "amax": 3,
    "multiply": 4,
}
_FLOAT_DATA = (torch.float16, torch.float32, torch.bfloat16)


@triton.jit
def _scatter_init_kernel(
    src_ptr,
    out_ptr,
    shadow_ptr,
    n,
    out_dims,
    src_strides,
    WRITE_SHADOW: tl.constexpr,
    FLOAT_BUF: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    src_off = linear_to_offset(offsets, out_dims, src_strides, ND)
    value = tl.load(src_ptr + src_off, mask=mask)
    tl.store(out_ptr + offsets, value, mask=mask)
    if WRITE_SHADOW:
        if FLOAT_BUF:
            tl.store(shadow_ptr + offsets, value.to(tl.float32), mask=mask)
        else:
            tl.store(shadow_ptr + offsets, value.to(tl.int64), mask=mask)


@triton.jit
def _scatter_apply_kernel(
    idx_ptr,
    upd_ptr,
    out_ptr,
    acc_ptr,
    n_upd,
    upd_dims,
    idx_strides,
    upd_strides,
    out_strides,
    AXIS_POS: tl.constexpr,
    OP: tl.constexpr,
    FLOAT_ACC: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_upd

    remaining = offsets
    idx_off = tl.zeros((BLOCK,), dtype=tl.int64)
    upd_off = tl.zeros((BLOCK,), dtype=tl.int64)
    dest_off = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(ND):
        coord = remaining % upd_dims[d]
        remaining = remaining // upd_dims[d]
        idx_off += coord * idx_strides[d]
        upd_off += coord * upd_strides[d]
        if d != AXIS_POS:
            dest_off += coord * out_strides[d]

    index_val = tl.load(idx_ptr + idx_off, mask=mask, other=0).to(tl.int64)
    dest_off += index_val * out_strides[AXIS_POS]
    update_val = tl.load(upd_ptr + upd_off, mask=mask, other=0)

    if OP == 0:
        tl.store(out_ptr + dest_off, update_val, mask=mask)
    else:
        if FLOAT_ACC:
            acc_val = update_val.to(tl.float32)
        else:
            acc_val = update_val.to(tl.int64)
        if OP == 1:
            tl.atomic_add(acc_ptr + dest_off, acc_val, mask=mask)
        elif OP == 2:
            tl.atomic_min(acc_ptr + dest_off, acc_val, mask=mask)
        else:
            tl.atomic_max(acc_ptr + dest_off, acc_val, mask=mask)


@triton.jit
def _scatter_mul_kernel(
    data_ptr,
    idx_ptr,
    upd_ptr,
    out_ptr,
    n_out,
    out_dims,
    data_strides,
    idx_dims,
    idx_strides,
    upd_strides,
    n_axis,
    AXIS_POS: tl.constexpr,
    FLOAT_ACC: tl.constexpr,
    OUT_KIND: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_out

    remaining = offsets
    data_off = tl.zeros((BLOCK,), dtype=tl.int64)
    idx_base = tl.zeros((BLOCK,), dtype=tl.int64)
    upd_base = tl.zeros((BLOCK,), dtype=tl.int64)
    axis_coord = tl.zeros((BLOCK,), dtype=tl.int64)
    in_bounds = tl.full((BLOCK,), True, dtype=tl.int1)
    for d in tl.static_range(ND):
        coord = remaining % out_dims[d]
        remaining = remaining // out_dims[d]
        data_off += coord * data_strides[d]
        if d == AXIS_POS:
            axis_coord = coord
        else:
            in_bounds = in_bounds & (coord < idx_dims[d])
            idx_base += coord * idx_strides[d]
            upd_base += coord * upd_strides[d]

    load_mask = mask & in_bounds
    data_val = tl.load(data_ptr + data_off, mask=mask, other=0)
    if FLOAT_ACC:
        acc = data_val.to(tl.float32)
    else:
        acc = data_val.to(tl.int64)

    s = 0
    while s < n_axis:
        iv = tl.load(
            idx_ptr + idx_base + s * idx_strides[AXIS_POS],
            mask=load_mask,
            other=-1,
        ).to(tl.int64)
        uv = tl.load(
            upd_ptr + upd_base + s * upd_strides[AXIS_POS],
            mask=load_mask,
            other=0,
        )
        if FLOAT_ACC:
            uv = uv.to(tl.float32)
        else:
            uv = uv.to(tl.int64)
        cond = (iv == axis_coord) & load_mask
        acc = tl.where(cond, acc * uv, acc)
        s += 1

    tl.store(out_ptr + offsets, cvt_out(acc, OUT_KIND), mask=mask)


@triton.jit
def _scatter_finalize_kernel(
    acc_ptr, out_ptr, n, FLOAT_ACC: tl.constexpr, OUT_KIND: tl.constexpr, BLOCK: tl.constexpr
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    if FLOAT_ACC:
        value = tl.load(acc_ptr + offsets, mask=mask, other=0.0).to(tl.float32)
    else:
        value = tl.load(acc_ptr + offsets, mask=mask, other=0).to(tl.int64)
    tl.store(out_ptr + offsets, cvt_out(value, OUT_KIND), mask=mask)


def scatter(
    data: torch.Tensor,
    dim: int,
    indices: torch.Tensor,
    updates: torch.Tensor,
    reduce: str = None,
) -> torch.Tensor:
    if not isinstance(data, torch.Tensor):
        raise TypeError("data must be a torch.Tensor")
    if not isinstance(indices, torch.Tensor) or not isinstance(updates, torch.Tensor):
        raise TypeError("indices and updates must be torch.Tensors")
    if data.dtype not in _SUPPORTED_DATA:
        raise TypeError(f"unsupported data dtype {data.dtype}")
    if updates.dtype != data.dtype:
        raise TypeError("updates dtype must match data dtype")
    if indices.dtype not in _SUPPORTED_INDEX:
        raise TypeError(f"unsupported indices dtype {indices.dtype}")
    if reduce not in _REDUCE_OPS:
        raise ValueError(f"unsupported reduce {reduce!r}")

    ndim = data.dim()
    if indices.dim() != ndim or updates.dim() != ndim:
        raise ValueError("data, indices and updates must have the same rank")
    if tuple(indices.shape) != tuple(updates.shape):
        raise ValueError("indices and updates must have the same shape")
    for d in range(ndim):
        if d == normalize_dim(dim, ndim):
            continue
        if indices.shape[d] > data.shape[d]:
            raise ValueError(
                f"indices dim {d} size {indices.shape[d]} exceeds data size {data.shape[d]}"
            )
    axis = normalize_dim(dim, ndim)

    shape = tuple(data.shape)
    n_out = data.numel()
    out = torch.empty(shape, dtype=data.dtype, device=data.device)
    if n_out == 0:
        return out

    out_dims = tuple(reversed(shape))
    data_strides = tuple(reversed(data.stride()))
    out_strides = tuple(reversed(shape_strides(shape)))
    idx_dims = tuple(reversed(tuple(indices.shape)))
    idx_strides = tuple(reversed(indices.stride()))
    upd_strides = tuple(reversed(updates.stride()))
    axis_pos = ndim - 1 - axis
    op = _REDUCE_OPS[reduce]
    out_kind = kind_of(data.dtype)
    float_data = data.dtype in _FLOAT_DATA
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)

    if reduce == "multiply":
        n_axis = int(indices.shape[axis])
        _scatter_mul_kernel[grid](
            data,
            indices,
            updates,
            out,
            n_out,
            out_dims,
            data_strides,
            idx_dims,
            idx_strides,
            upd_strides,
            n_axis,
            AXIS_POS=axis_pos,
            FLOAT_ACC=float_data,
            OUT_KIND=out_kind,
            ND=ndim,
            BLOCK=block,
            enable_fp_fusion=False,
        )
        return out

    n_upd = indices.numel()
    write_shadow = op != 0
    if write_shadow:
        if float_data:
            shadow = torch.empty(shape, dtype=torch.float32, device=data.device)
        else:
            shadow = torch.empty(shape, dtype=torch.int64, device=data.device)
    else:
        shadow = out

    _scatter_init_kernel[grid](
        data,
        out,
        shadow,
        n_out,
        out_dims,
        data_strides,
        WRITE_SHADOW=write_shadow,
        FLOAT_BUF=float_data,
        ND=ndim,
        BLOCK=block,
    )

    if n_upd > 0:
        upd_block = block_for(n_upd, _BLOCK)
        upd_grid = (triton.cdiv(n_upd, upd_block),)
        _scatter_apply_kernel[upd_grid](
            indices,
            updates,
            out,
            shadow,
            n_upd,
            idx_dims,
            idx_strides,
            upd_strides,
            out_strides,
            AXIS_POS=axis_pos,
            OP=op,
            FLOAT_ACC=float_data,
            ND=ndim,
            BLOCK=upd_block,
        )

    if write_shadow:
        _scatter_finalize_kernel[grid](
            shadow,
            out,
            n_out,
            FLOAT_ACC=float_data,
            OUT_KIND=out_kind,
            BLOCK=block,
        )
    return out
