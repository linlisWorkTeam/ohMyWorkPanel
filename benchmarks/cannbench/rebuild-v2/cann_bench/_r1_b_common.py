"""Shared, non-exported helpers for the DSH R1-B (rebuild-v2) candidates.

Only real Triton device-side computation lives here.  The wrappers in the
individual candidate modules use Torch exclusively for allocation and shape /
stride / dtype / device metadata.
"""

import torch
import triton
import triton.language as tl

# Output/input element kind.  These are ordinary Python constants: they are only
# ever passed as ``tl.constexpr`` kernel arguments and compared against integer
# literals inside kernels (never referenced as JIT globals).
KIND_FP16 = 0
KIND_BF16 = 1
KIND_FP32 = 2
KIND_INT8 = 3
KIND_INT32 = 4
KIND_INT64 = 5

_FLOAT_KINDS = {
    torch.float16: KIND_FP16,
    torch.bfloat16: KIND_BF16,
    torch.float32: KIND_FP32,
}


def float_kind(dtype):
    if dtype not in _FLOAT_KINDS:
        raise TypeError(
            f"unsupported float dtype {dtype}; expected float16, bfloat16 or float32"
        )
    return _FLOAT_KINDS[dtype]


@triton.jit
def bf16_rne(value):
    """Round an fp32 value to bfloat16 with round-to-nearest-even.

    The CPU Triton interpreter truncates fp32->bf16 in some paths; doing the
    rounding explicitly keeps the converted value exactly representable so the
    subsequent store cannot change it.
    """
    bits = value.to(tl.int32, bitcast=True)
    lsb = (bits >> 16) & 1
    rounded = ((bits + 0x7FFF + lsb) & -65536).to(tl.float32, bitcast=True)
    finite = (bits & 0x7F800000) != 0x7F800000
    return tl.where(finite & (value != 0.0), rounded, value).to(tl.bfloat16)


@triton.jit
def store_float(ptr, offs, value, mask, KIND: tl.constexpr):
    """Store an fp32 value into a float16/bfloat16/float32 output buffer."""
    if KIND == 0:
        tl.store(ptr + offs, value.to(tl.float16), mask=mask)
    elif KIND == 1:
        tl.store(ptr + offs, bf16_rne(value), mask=mask)
    else:
        tl.store(ptr + offs, value, mask=mask)


@triton.jit
def store_any(ptr, offs, value, mask, KIND: tl.constexpr):
    """Store into a tensor of any supported output dtype."""
    if KIND == 0:
        tl.store(ptr + offs, value.to(tl.float16), mask=mask)
    elif KIND == 1:
        tl.store(ptr + offs, bf16_rne(value), mask=mask)
    elif KIND == 2:
        tl.store(ptr + offs, value, mask=mask)
    elif KIND == 3:
        tl.store(ptr + offs, value.to(tl.int8), mask=mask)
    elif KIND == 4:
        tl.store(ptr + offs, value.to(tl.int32), mask=mask)
    else:
        tl.store(ptr + offs, value.to(tl.int64), mask=mask)


@triton.jit
def round_float(value, KIND: tl.constexpr):
    """Round an fp32 value to the tensor's storage dtype and back to fp32."""
    if KIND == 0:
        return value.to(tl.float16).to(tl.float32)
    elif KIND == 1:
        return bf16_rne(value).to(tl.float32)
    else:
        return value


def grid_1d(n, block):
    return (triton.cdiv(n, block),)
