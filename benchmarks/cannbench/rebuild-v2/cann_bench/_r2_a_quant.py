import triton
import triton.language as tl


@triton.jit
def row_offset(row, SHAPE: tl.constexpr, STRIDES: tl.constexpr):
    offset = 0
    for i in tl.static_range(len(SHAPE) - 1, -1, -1):
        offset += (row % SHAPE[i]) * STRIDES[i]
        row //= SHAPE[i]
    return offset


@triton.jit
def cast_float(value, DTYPE: tl.constexpr):
    if DTYPE == tl.bfloat16:
        value = value.to(tl.float32)
        bits = value.to(tl.uint32, bitcast=True)
        # Round before the cast so interpreters with a truncating conversion
        # and backends with a nearest-even conversion produce the same result.
        rounded = (bits + 0x7fff + ((bits >> 16) & 1)) & 0xffff0000
        special = (bits & 0x7f800000) == 0x7f800000
        bits = tl.where(special, tl.where(value != value, bits | 0x00400000, bits), rounded)
        value = bits.to(tl.float32, bitcast=True)
    return value.to(DTYPE)


@triton.jit
def quantize(v, valid, FLOOR_BEFORE: tl.constexpr, FLOOR: tl.constexpr = 1e-12):
    magnitude = tl.max(tl.where(valid, tl.abs(v), 0), 0)
    if FLOOR_BEFORE:
        scale = tl.maximum(magnitude, FLOOR) / 127.0
    else:
        scale = tl.maximum(magnitude / 127.0, FLOOR)
    scale = tl.where(tl.sum((valid & (v != v)).to(tl.int32), 0) > 0, float("nan"), scale)
    q = tl.div_rn(v, scale)
    lo = tl.floor(q)
    fraction = q - lo
    q = lo + ((fraction > 0.5) | ((fraction == 0.5) & ((lo.to(tl.int32) & 1) != 0))).to(tl.float32)
    q = tl.where(q == q, tl.minimum(tl.maximum(q, -128), 127), 0)
    return q.to(tl.int8), scale


@triton.jit
def quant_rows(X, X2, G, W, A, SM, Y, ADD, S,
               SHAPE: tl.constexpr, XS: tl.constexpr, X2S: tl.constexpr,
               GS: tl.constexpr, WS: tl.constexpr, AS: tl.constexpr, SMS: tl.constexpr,
               N: tl.constexpr, B: tl.constexpr, MODE: tl.constexpr,
               DEQUANT: tl.constexpr, SMOOTH: tl.constexpr, LEFT: tl.constexpr,
               EPS: tl.constexpr):
    row = tl.program_id(0)
    i = tl.arange(0, B)
    valid = i < N
    base = row_offset(row, SHAPE, XS)
    v = tl.load(X + base + i * XS[-1], valid, 0).to(tl.float32)
    if MODE == 1:
        base2 = row_offset(row, SHAPE, X2S)
        v += tl.load(X2 + base2 + i * X2S[-1], valid, 0).to(tl.float32)
        tl.store(ADD + row * N + i, cast_float(v, ADD.dtype.element_ty), valid)
        rms = tl.sqrt_rn(tl.sum(v * v, 0) / N + EPS)
        v = tl.div_rn(v, rms) * tl.load(G + i * GS, valid, 0).to(tl.float32)
    if MODE == 2:
        rhs = tl.load(X + base + (i + N) * XS[-1], valid, 0).to(tl.float32)
        if DEQUANT:
            a = tl.load(A + row * AS).to(tl.float32)
            v = (v * tl.load(W + i * WS, valid, 0)) * a
            rhs = (rhs * tl.load(W + (i + N) * WS, valid, 0)) * a
        if LEFT:
            v = (v / (1 + tl.exp(-v))) * rhs
        else:
            v = (rhs / (1 + tl.exp(-rhs))) * v
        if SMOOTH:
            v *= tl.load(SM + i * SMS, valid, 0)
    q, scale = quantize(v, valid, MODE != 2)
    tl.store(Y + row * N + i, q, valid)
    tl.store(S + row, scale)
