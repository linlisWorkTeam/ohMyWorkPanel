import itertools

import torch
import triton
import triton.language as tl


@triton.jit
def _fill(Out, N: tl.constexpr):
    i = tl.program_id(0) * 256 + tl.arange(0, 256)
    tl.store(Out + i, 0, i < N)


@triton.jit
def _copy(X, Out, N: tl.constexpr):
    i = tl.program_id(0) * 256 + tl.arange(0, 256)
    tl.store(Out + i, tl.load(X + i, i < N, 0), i < N)


def zero_buffer(x, shape, dtype):
    y = torch.empty(shape, dtype=dtype, device=x.device)
    if y.numel():
        _fill[(triton.cdiv(y.numel(), 256),)](y, y.numel())
    return y


def cast_buffer(x, dtype):
    if x.dtype == dtype:
        return x
    y = torch.empty(x.shape, dtype=dtype, device=x.device)
    if y.numel():
        _copy[(triton.cdiv(y.numel(), 256),)](x, y, y.numel())
    return y


def sequence_lengths(value, total, batch, packed, allow_zero=False):
    if isinstance(value, torch.Tensor):
        value = [int(value[index].item())
                 for index in itertools.product(*(range(n) for n in value.shape))]
    elif isinstance(value, (int, float)):
        value = [value]
    if value is None or (not value and not allow_zero):
        if packed:
            each, remainder = divmod(total, batch)
            lengths = [each + (i < remainder) for i in range(batch)]
        else:
            lengths = [total] * batch
    else:
        lengths = [int(n) for n in value]
        if not lengths or any(n < 0 for n in lengths):
            raise ValueError('invalid sequence lengths')
        if packed and lengths[-1] == total and lengths == sorted(lengths):
            lengths = [n - prev for prev, n in zip([0, *lengths], lengths)]
    if packed and sum(lengths) != total or not packed and (
        len(lengths) != batch or any(n > total for n in lengths)
    ):
        raise ValueError('sequence lengths do not match tensor extents')
    if not allow_zero and any(n <= 0 for n in lengths):
        raise ValueError('sequence lengths must be positive')
    return lengths


def sequence_view(x, packed, batch, start, rank):
    strides = x.stride()
    return ((start if packed else batch) * strides[0],
            strides if packed else strides[-rank:])
