import torch
import triton
import triton.language as tl


@triton.jit
def _check(X, Flag, shape: tl.constexpr, strides: tl.constexpr, size: tl.constexpr,
           limit: tl.constexpr):
    i = tl.program_id(0) * 256 + tl.arange(0, 256)
    remainder = i
    offset = tl.full((256,), 0, tl.int64)
    for j in tl.static_range(len(shape) - 1, -1, -1):
        offset += remainder % shape[j] * strides[j]
        remainder = remainder // shape[j]
    x = tl.load(X + offset, i < size, 0)
    if limit is None:
        invalid = (x != x) | (tl.abs(x) == float('inf'))
    else:
        x = x.to(tl.int64)
        invalid = (x < 0) | (x >= limit)
    tl.store(Flag + tl.program_id(0), tl.sum((invalid & (i < size)).to(tl.int32), 0))


@triton.jit
def _reduce(Flags, Out, N: tl.constexpr):
    i = tl.arange(0, 256)
    count = tl.full((256,), 0, tl.int32)
    for block in range(tl.cdiv(N, 256)):
        j = block * 256 + i
        count |= tl.load(Flags + j, j < N, 0)
    tl.store(Out, tl.max(count, 0))


def validate_values(x, message, limit=None):
    if not x.numel():
        return
    blocks = triton.cdiv(x.numel(), 256)
    flags = torch.empty((blocks,), device=x.device, dtype=torch.int32)
    result = torch.empty((), device=x.device, dtype=torch.int32)
    _check[(blocks,)](x, flags, tuple(x.shape), x.stride(), x.numel(), limit)
    _reduce[(1,)](flags, result, blocks)
    if result.item():
        raise ValueError(message)
