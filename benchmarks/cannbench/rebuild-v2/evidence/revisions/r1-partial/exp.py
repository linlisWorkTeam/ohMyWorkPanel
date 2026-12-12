import math
import struct

import torch
import triton
import triton.language as tl

_SUPPORTED_DTYPES = (torch.float16, torch.bfloat16, torch.float32)
_BLOCK = 1024
_KIND_FP16 = 0
_KIND_BF16 = 1
_KIND_FP32 = 2


def _as_f32(value):
    return struct.unpack("f", struct.pack("f", float(value)))[0]


@triton.jit
def _bf16_rne(value):
    bits = value.to(tl.int32, bitcast=True)
    lsb = (bits >> 16) & 1
    rounded = ((bits + 0x7FFF + lsb) & -65536).to(tl.float32, bitcast=True)
    finite = (bits & 0x7F800000) != 0x7F800000
    return tl.where(finite & (value != 0.0), rounded, value).to(tl.bfloat16)


@triton.jit
def _exp_kernel(
    x_ptr,
    y_ptr,
    n_elements,
    dims,
    x_strides,
    scale,
    shift,
    log_base,
    USE_LOG: tl.constexpr,
    OUT_KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n_elements

    remaining = offsets
    src = tl.zeros((BLOCK,), dtype=tl.int64)
    for d in tl.static_range(len(dims)):
        src += (remaining % dims[d]) * x_strides[d]
        remaining = remaining // dims[d]

    values = tl.load(x_ptr + src, mask=mask, other=0.0)
    work = values.to(tl.float32)
    work = work * scale
    work = work + shift
    if USE_LOG:
        work = work * log_base
    result = tl.exp(work)

    if OUT_KIND == 0:
        result = result.to(tl.float16)
    elif OUT_KIND == 1:
        result = _bf16_rne(result)

    tl.store(y_ptr + offsets, result, mask=mask)


def exp(
    x: torch.Tensor,
    base: float = -1.0,
    scale: float = 1.0,
    shift: float = 0.0,
) -> torch.Tensor:
    if not isinstance(x, torch.Tensor):
        raise TypeError(f"x must be a torch.Tensor, got {type(x).__name__}")
    if x.dtype not in _SUPPORTED_DTYPES:
        raise TypeError(
            f"unsupported dtype {x.dtype}; expected one of float16, bfloat16, float32"
        )

    if base > 0:
        base_f32 = _as_f32(base)
        if base_f32 == 0.0:
            log_base = float("-inf")
        elif math.isinf(base_f32):
            log_base = float("inf")
        else:
            log_base = _as_f32(math.log(base_f32))
        use_log = True
    else:
        log_base = 0.0
        use_log = False

    out = torch.empty(x.shape, dtype=x.dtype, device=x.device)
    n_elements = x.numel()
    if n_elements == 0:
        return out

    if x.dtype == torch.float16:
        out_kind = _KIND_FP16
    elif x.dtype == torch.bfloat16:
        out_kind = _KIND_BF16
    else:
        out_kind = _KIND_FP32

    dims = tuple(reversed(x.shape))
    x_strides = tuple(reversed(x.stride()))
    grid = (triton.cdiv(n_elements, _BLOCK),)
    _exp_kernel[grid](
        x,
        out,
        n_elements,
        dims,
        x_strides,
        _as_f32(scale),
        _as_f32(shift),
        log_base,
        USE_LOG=use_log,
        OUT_KIND=out_kind,
        BLOCK=_BLOCK,
        enable_fp_fusion=False,
    )
    return out
