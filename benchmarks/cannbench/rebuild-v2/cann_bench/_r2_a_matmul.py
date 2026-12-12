import triton
import triton.language as tl

from ._r2_a_quant import cast_float, row_offset


def broadcast_strides(tensor, shape):
    padding = len(shape) - tensor.ndim
    return (0,) * padding + tuple(
        stride if size != 1 else 0 for size, stride in zip(tensor.shape, tensor.stride())
    )


@triton.jit
def matmul(X, W, S, O, P, BIAS, Y, GROUP,
           BATCH: tl.constexpr, XS: tl.constexpr, WS: tl.constexpr,
           SS: tl.constexpr, OS: tl.constexpr, PS: tl.constexpr, BS: tl.constexpr,
           QSH: tl.constexpr, QS: tl.constexpr, M: tl.constexpr, N: tl.constexpr, K: tl.constexpr,
           TILE: tl.constexpr, MODE: tl.constexpr, HAS_O: tl.constexpr,
           HAS_P: tl.constexpr, BIAS_MODE: tl.constexpr,
           START: tl.constexpr, E: tl.constexpr, GROUP_STRIDE: tl.constexpr):
    index = tl.program_id(0)
    batch = index // (M * N)
    row = index // N % M + START
    col = index % N
    xbase = row_offset(batch, BATCH, XS) + row * XS[-2]
    wbase = row_offset(batch, BATCH, WS)
    expert = 0
    if E > 0:
        for g in range(E - 1):
            expert += (row >= tl.load(GROUP + g * GROUP_STRIDE)).to(tl.int32)
        wbase += expert * WS[0]
    k = tl.arange(0, TILE)
    if MODE == 2:
        acc = tl.full((TILE,), 0, tl.int32)
    else:
        acc = tl.full((TILE,), 0, tl.float32)
    for start in range(tl.cdiv(K, TILE)):
        j = start * TILE + k
        a = tl.load(X + xbase + j * XS[-1], j < K, 0)
        if MODE == 1:
            flat = col * (K // 2) + j // 32 * 16 + j % 16
            off = row_offset(flat, QSH, QS)
            packed = tl.load(W + off, j < K, 0).to(tl.uint32)
            bits = (packed >> ((j // 16 % 2) * 4)) & 15
            scale = tl.load(S + col * SS[0] + j // 32 * SS[1], j < K, 0)
            w = (bits.to(tl.int32) - 8).to(tl.float32) * scale.to(tl.float32)
        else:
            w = tl.load(W + wbase + j * WS[-2] + col * WS[-1], j < K, 0)
        if MODE == 3:
            dtype: tl.constexpr = X.dtype.element_ty
            w = w.to(tl.float32)
            if HAS_O:
                offset = cast_float(tl.load(O + col * OS[-1]), dtype).to(tl.float32)
                w = cast_float(w + offset, dtype).to(tl.float32)
            scale = cast_float(tl.load(S + col * SS[-1]), dtype).to(tl.float32)
            w = cast_float(w * scale, dtype).to(tl.float32)
        if MODE == 2:
            acc += a.to(tl.int32) * w.to(tl.int32)
        else:
            product = a.to(tl.float32) * w.to(tl.float32)
            acc += tl.where(j < K, product, 0.0)
    result = tl.sum(acc, 0)
    if BIAS_MODE:
        if MODE == 0:
            bias = tl.load(BIAS + expert * BS[0] + col * BS[-1])
        else:
            bias_base = row_offset(batch, BATCH, BS)
            bias = tl.load(BIAS + bias_base + row * BS[-2] + col * BS[-1])
    if MODE == 2:
        if BIAS_MODE == 1:
            result = result.to(tl.int64) + bias.to(tl.int64)
        result = result.to(tl.float32)
        result *= tl.load(S + col * SS[-1]).to(tl.float32)
        if HAS_O:
            result += tl.load(O + col * OS[-1]).to(tl.float32)
        if HAS_P:
            pbase = row_offset(batch, BATCH, PS)
            result *= tl.load(P + pbase + row * PS[-2]).to(tl.float32)
        if BIAS_MODE == 2:
            result += bias.to(tl.float32)
    elif BIAS_MODE:
        result += bias.to(tl.float32)
    if E > 0:
        if MODE == 4:
            result *= tl.load(P + row * PS[-2])
            result *= tl.load(S + expert * SS[0] + col * SS[-1])
    elif MODE == 4:
        result *= tl.load(P + row * PS[-2])
        result *= tl.load(S + col * SS[-1])
    tl.store(Y + index + START * N, cast_float(result, Y.dtype.element_ty))
