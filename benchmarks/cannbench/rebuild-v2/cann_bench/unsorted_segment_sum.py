import torch
import triton
import triton.language as tl

from ._r1_a_common import (
    block_for,
    cvt_out,
    kind_of,
    linear_to_offset,
    product,
    shape_strides,
)

_BLOCK = 1024
_SUPPORTED_DATA = (
    torch.float16,
    torch.bfloat16,
    torch.float32,
    torch.int32,
    torch.int64,
)
_SUPPORTED_IDS = (torch.int32, torch.int64)
_FLOAT_DATA = (torch.float16, torch.bfloat16, torch.float32)


@triton.jit
def _zero_kernel(ptr, n, BLOCK: tl.constexpr):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    tl.store(ptr + offsets, tl.zeros((BLOCK,), dtype=tl.float32), mask=mask)


@triton.jit
def _zero_int_kernel(ptr, n, BLOCK: tl.constexpr):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    tl.store(ptr + offsets, tl.zeros((BLOCK,), dtype=tl.int64), mask=mask)


@triton.jit
def _uss_kernel(
    data_ptr,
    ids_ptr,
    acc_ptr,
    n_data,
    data_dims,
    data_strides,
    rest_strides,
    id_stride,
    rest_size,
    FLOAT_ACC: tl.constexpr,
    ND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_data

    remaining = offsets
    data_off = tl.zeros((BLOCK,), dtype=tl.int64)
    rest_off = tl.zeros((BLOCK,), dtype=tl.int64)
    row = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(ND):
        coord = remaining % data_dims[d]
        remaining = remaining // data_dims[d]
        data_off += coord * data_strides[d]
        if d == ND - 1:
            row = coord
        else:
            rest_off += coord * rest_strides[d]

    seg = tl.load(ids_ptr + row * id_stride, mask=mask, other=0).to(tl.int64)
    dest = seg * rest_size + rest_off
    value = tl.load(data_ptr + data_off, mask=mask, other=0)
    if FLOAT_ACC:
        acc_val = value.to(tl.float32)
    else:
        acc_val = value.to(tl.int64)
    tl.atomic_add(acc_ptr + dest, acc_val, mask=mask)


@triton.jit
def _uss_finalize_kernel(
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


def unsorted_segment_sum(
    data: torch.Tensor, segment_ids: torch.Tensor, num_segments: int
) -> torch.Tensor:
    if not isinstance(data, torch.Tensor) or not isinstance(segment_ids, torch.Tensor):
        raise TypeError("data and segment_ids must be torch.Tensors")
    if data.dtype not in _SUPPORTED_DATA:
        raise TypeError(f"unsupported data dtype {data.dtype}")
    if segment_ids.dtype not in _SUPPORTED_IDS:
        raise TypeError(f"unsupported segment_ids dtype {segment_ids.dtype}")
    if data.dim() < 1:
        raise ValueError("data requires rank >= 1")
    num_segments = int(num_segments)
    if num_segments < 0:
        raise ValueError("num_segments must be non-negative")
    if segment_ids.numel() != data.shape[0]:
        raise ValueError("segment_ids length must equal data.shape[0]")

    shape = tuple(data.shape)
    rest_shape = shape[1:]
    rest_size = product(rest_shape)
    out_shape = (num_segments,) + rest_shape
    out = torch.empty(out_shape, dtype=data.dtype, device=data.device)
    n_out = out.numel()
    if n_out == 0:
        return out

    float_data = data.dtype in _FLOAT_DATA
    out_kind = kind_of(data.dtype)
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)
    if float_data:
        acc = torch.empty(out_shape, dtype=torch.float32, device=data.device)
        _zero_kernel[grid](acc, n_out, BLOCK=block)
    else:
        acc = torch.empty(out_shape, dtype=torch.int64, device=data.device)
        _zero_int_kernel[grid](acc, n_out, BLOCK=block)

    n_data = data.numel()
    if n_data > 0:
        ndim = data.dim()
        data_dims = tuple(reversed(shape))
        data_strides = tuple(reversed(data.stride()))
        rest_strides = tuple(reversed(shape_strides(rest_shape)))
        id_stride = segment_ids.stride(0) if segment_ids.dim() > 0 else 0
        data_block = block_for(n_data, _BLOCK)
        data_grid = (triton.cdiv(n_data, data_block),)
        _uss_kernel[data_grid](
            data,
            segment_ids,
            acc,
            n_data,
            data_dims,
            data_strides,
            rest_strides,
            id_stride,
            rest_size,
            FLOAT_ACC=float_data,
            ND=ndim,
            BLOCK=data_block,
        )

    _uss_finalize_kernel[grid](
        acc, out, n_out, FLOAT_ACC=float_data, OUT_KIND=out_kind, BLOCK=block
    )
    return out
