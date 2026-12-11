import torch
import triton
import triton.language as tl

from ._r1_a_common import (
    KIND_BF16,
    KIND_FP16,
    KIND_FP32,
    block_for,
    cvt_out,
    kind_of,
    linear_to_offset,
    normalize_dim,
)

_BLOCK = 1024
_SUPPORTED = (torch.float16, torch.bfloat16, torch.float32)


@triton.jit
def _swi_glu_kernel(
    x_ptr,
    y_ptr,
    n_out,
    out_dims,
    x_strides,
    half,
    DIM_POS: tl.constexpr,
    ND: tl.constexpr,
    OUT_KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_out

    remaining = offsets
    src0 = tl.zeros((BLOCK,), dtype=tl.int64)
    src1 = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(ND):
        coord = remaining % out_dims[d]
        remaining = remaining // out_dims[d]
        src0 += coord * x_strides[d]
        if d == DIM_POS:
            src1 += (coord + half) * x_strides[d]
        else:
            src1 += coord * x_strides[d]

    x0 = tl.load(x_ptr + src0, mask=mask, other=0.0).to(tl.float32)
    x1 = tl.load(x_ptr + src1, mask=mask, other=0.0).to(tl.float32)
    silu = x0 * tl.sigmoid(x0)
    result = silu * x1
    tl.store(y_ptr + offsets, cvt_out(result, OUT_KIND), mask=mask)


def swi_glu(input: torch.Tensor, dim: int = -1) -> torch.Tensor:
    if not isinstance(input, torch.Tensor):
        raise TypeError(f"input must be a torch.Tensor, got {type(input).__name__}")
    if input.dtype not in _SUPPORTED:
        raise TypeError(f"unsupported dtype {input.dtype}")
    ndim = input.dim()
    if ndim == 0:
        raise ValueError("swi_glu requires a tensor with rank >= 1")
    axis = normalize_dim(dim, ndim)
    size = input.shape[axis]
    if size % 2 != 0:
        raise ValueError(f"dimension {axis} size {size} must be even")

    out_shape = list(input.shape)
    out_shape[axis] = size // 2
    out = torch.empty(tuple(out_shape), dtype=input.dtype, device=input.device)
    n_out = out.numel()
    if n_out == 0:
        return out

    out_dims = tuple(reversed(out_shape))
    x_strides = tuple(reversed(input.stride()))
    dim_pos = ndim - 1 - axis
    kind = kind_of(input.dtype)
    if kind not in (KIND_FP16, KIND_BF16, KIND_FP32):
        raise TypeError(f"unsupported dtype {input.dtype}")
    block = block_for(n_out, _BLOCK)
    grid = (triton.cdiv(n_out, block),)
    _swi_glu_kernel[grid](
        input,
        out,
        n_out,
        out_dims,
        x_strides,
        size // 2,
        DIM_POS=dim_pos,
        ND=ndim,
        OUT_KIND=kind,
        BLOCK=block,
        enable_fp_fusion=False,
    )
    return out
