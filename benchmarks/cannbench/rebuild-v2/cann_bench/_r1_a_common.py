"""Shared helpers for the R1-A batch (OpenCode).

Only pure metadata helpers and Triton JIT utilities live here; no candidate
tensor computation is performed outside Triton kernels.
"""

import math
import struct

import torch
import triton
import triton.language as tl

KIND_FP16 = 0
KIND_BF16 = 1
KIND_FP32 = 2
KIND_INT8 = 3
KIND_UINT8 = 4
KIND_INT16 = 5
KIND_INT32 = 6
KIND_INT64 = 7

_TORCH_TO_KIND = {
    torch.float16: KIND_FP16,
    torch.bfloat16: KIND_BF16,
    torch.float32: KIND_FP32,
    torch.int8: KIND_INT8,
    torch.uint8: KIND_UINT8,
    torch.int16: KIND_INT16,
    torch.int32: KIND_INT32,
    torch.int64: KIND_INT64,
}

INT_KINDS = (KIND_INT8, KIND_UINT8, KIND_INT16, KIND_INT32, KIND_INT64)


def kind_of(dtype):
    try:
        return _TORCH_TO_KIND[dtype]
    except KeyError as exc:
        raise TypeError(f"unsupported dtype {dtype}") from exc


def f32(value):
    """Round a Python float to float32 (used for launch scalars)."""
    return struct.unpack("f", struct.pack("f", float(value)))[0]


def next_pow2(value):
    value = int(value)
    if value <= 1:
        return 1
    return 1 << (value - 1).bit_length()


def product(seq):
    out = 1
    for item in seq:
        out *= int(item)
    return out


@triton.jit
def bf16_rne(value):
    bits = value.to(tl.int32, bitcast=True)
    lsb = (bits >> 16) & 1
    rounded = ((bits + 0x7FFF + lsb) & -65536).to(tl.float32, bitcast=True)
    finite = (bits & 0x7F800000) != 0x7F800000
    return tl.where(finite & (value != 0.0), rounded, value).to(tl.bfloat16)


@triton.jit
def cvt_out(value, KIND: tl.constexpr):
    if KIND == 0:
        return value.to(tl.float16)
    elif KIND == 1:
        return bf16_rne(value)
    elif KIND == 2:
        return value.to(tl.float32)
    elif KIND == 3:
        return value.to(tl.int8)
    elif KIND == 4:
        return value.to(tl.uint8)
    elif KIND == 5:
        return value.to(tl.int16)
    elif KIND == 6:
        return value.to(tl.int32)
    else:
        return value.to(tl.int64)


@triton.jit
def linear_to_offset(index, dims, strides, ND: tl.constexpr):
    """Map a flat linear index (minor-dimension-first ``dims``) to a byte/elem offset."""
    offset = tl.zeros(index.shape, dtype=tl.int64)
    remaining = index
    for d in tl.static_range(ND):
        coord = remaining % dims[d]
        remaining = remaining // dims[d]
        offset += coord * strides[d]
    return offset


def make_contig_strides(shape):
    strides = []
    acc = 1
    for dim in reversed(shape):
        strides.append(acc)
        acc *= int(dim)
    return tuple(reversed(strides))


def broadcast_shapes(*shapes):
    ndim = max(len(s) for s in shapes)
    out = []
    for axis in range(ndim):
        size = 1
        for shape in shapes:
            pos = len(shape) - ndim + axis
            if pos >= 0:
                dim = int(shape[pos])
                if dim != 1:
                    if size != 1 and size != dim:
                        raise ValueError(f"shapes {shapes} are not broadcastable")
                    size = dim
        out.append(size)
    return tuple(out)


def broadcast_strides(shape, strides, target_shape):
    """Return effective strides against ``target_shape`` using 0 for broadcast axes."""
    ndim = len(target_shape)
    pad = ndim - len(shape)
    out = []
    for axis in range(ndim):
        pos = axis - pad
        if pos < 0:
            out.append(0)
        else:
            dim = int(shape[pos])
            out.append(0 if dim == 1 and target_shape[axis] != 1 else int(strides[pos]))
    return tuple(out)


def shape_strides(shape):
    strides = []
    acc = 1
    for dim in reversed(shape):
        strides.append(acc)
        acc *= int(dim)
    return tuple(reversed(strides))


def is_contiguous(shape, strides):
    expected = 1
    for dim, stride in zip(reversed(shape), reversed(strides)):
        if dim != 1:
            if int(stride) != expected:
                return False
            expected *= int(dim)
    return True


def normalize_dim(dim, ndim):
    if ndim == 0:
        return 0
    if dim < 0:
        dim += ndim
    if dim < 0 or dim >= ndim:
        raise IndexError(f"dim {dim} out of range for rank {ndim}")
    return dim


def block_for(length, cap=4096):
    if length <= cap:
        return next_pow2(length)
    return cap
