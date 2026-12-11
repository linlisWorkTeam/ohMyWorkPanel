import torch
import triton
import triton.language as tl

from ._r2_a_quant import row_offset


@triton.jit
def _mx(X, Y, S, SH: tl.constexpr, XS: tl.constexpr, YS: tl.constexpr,
        SS: tl.constexpr, XAX: tl.constexpr, YAX: tl.constexpr, SAX: tl.constexpr,
        N: tl.constexpr, SIZE: tl.constexpr, B: tl.constexpr, EMAX: tl.constexpr,
        MIN_EXP: tl.constexpr, MANT: tl.constexpr, BIAS: tl.constexpr,
        MAX: tl.constexpr, DST: tl.constexpr, ROUND: tl.constexpr):
    row, block = tl.program_id(0), tl.program_id(1)
    lane = tl.arange(0, B)
    i = block * SIZE + lane
    valid = (i < N) & (lane < SIZE)
    x = tl.load(X + row_offset(row, SH, XS) + i * XAX, valid, 0).to(tl.float32)
    magnitude = tl.max(tl.where(x == x, tl.abs(x), 0), 0)
    bits = magnitude.to(tl.int32, bitcast=True)
    exponent = tl.maximum((bits >> 23) - 127 - EMAX, -127)
    exceptional = (tl.sum((x != x).to(tl.int32), 0) > 0) | (magnitude == float("inf")) | (exponent > 127)
    code = tl.where(exceptional, 255, exponent + 127)
    tl.store(S + row_offset(row, SH, SS) + block * SAX, code)
    scale_bits = tl.where(exponent == -127, 0x00400000, (exponent + 127) << 23)
    scale = scale_bits.to(tl.float32, bitcast=True)
    v = tl.div_rn(x, scale)
    power = tl.maximum(tl.floor(tl.log2(tl.abs(v) + (v == 0).to(tl.float32))), MIN_EXP)
    step = tl.exp2(power) / (1 << MANT)
    q = v / step
    if ROUND == "floor":
        q = tl.floor(q)
    elif ROUND == "round":
        q = tl.where(q < 0, -1.0, 1.0) * tl.floor(tl.abs(q) + 0.5)
    else:
        lo = tl.floor(q)
        f = q - lo
        q = lo + ((f > 0.5) | ((f == 0.5) & ((lo.to(tl.int32) & 1) != 0))).to(tl.float32)
    v = q * step
    v = tl.where(exceptional | (v != v), 0.0, tl.clamp(v, -MAX, MAX))
    raw = v.to(tl.uint32, bitcast=True)
    sign = x.to(tl.uint32, bitcast=True) >> 31
    if ROUND == "round":
        sign = tl.where(x == 0, 0, sign)
    sign = tl.where(exceptional, 0, sign)
    mag = tl.abs(v)
    if DST == 40:
        enc = tl.where(mag <= 2.0, mag * 2, tl.where(mag <= 4.0, mag + 2, 7)).to(tl.int32)
    elif DST == 41:
        enc = (mag * 4).to(tl.int32)
    else:
        exp = ((raw >> 23) & 255).to(tl.int32) - 127
        fraction = raw & 0x7fffff
        enc = ((exp + BIAS) << MANT) | (fraction >> (23 - MANT)).to(tl.int32)
        sub = (tl.where(exp < 1 - BIAS, mag, 0) * (2.0 ** (BIAS - 1 + MANT))).to(tl.int32)
        enc = tl.where(exp >= 1 - BIAS, enc, sub)
    encoded = enc | (sign << (3 if DST >= 40 else 7))
    tl.store(Y + row_offset(row, SH, YS) + i * YAX, encoded, valid)


@triton.jit
def _pack(X, Y, N: tl.constexpr, B: tl.constexpr):
    i = tl.program_id(0) * B + tl.arange(0, B)
    lo = tl.load(X + 2 * i, i < N, 0)
    hi = tl.load(X + 2 * i + 1, i < N, 0)
    tl.store(Y + i, lo | (hi << 4), i < N)


def dynamic_mx_quant(x, axis=-1, round_mode="rint", dst_type=40, blocksize=32):
    formats = {35: (15, -14, 2, 15, 57344.0, torch.float8_e5m2),
               36: (8, -6, 3, 7, 448.0, torch.float8_e4m3fn),
               40: (2, 0, 1, 0, 6.0, torch.uint8),
               41: (0, 0, 2, 0, 1.75, torch.uint8)}
    if not x.is_floating_point() or dst_type not in formats:
        raise RuntimeError("unsupported MX dtype")
    axis = axis + x.ndim if axis < 0 else axis
    if not 0 <= axis < x.ndim:
        raise RuntimeError("invalid MX axis")
    if not 0 < blocksize <= 1024 or blocksize % 32 or (x.dtype == torch.float32 and blocksize != 32):
        raise RuntimeError("invalid MX blocksize")
    if round_mode not in ("rint", "floor", "round"):
        raise RuntimeError("invalid MX rounding mode")
    if dst_type >= 40 and x.size(-1) % 2:
        raise RuntimeError("FP4 requires an even last dimension")
    emax, min_exp, mant, bias, maximum, dtype = formats[dst_type]
    n = x.size(axis)
    blocks = triton.cdiv(n, blocksize)
    shape = list(x.shape)
    shape[axis] = blocks
    raw_scale = torch.empty(shape, dtype=torch.uint8, device=x.device)
    raw = torch.empty(x.shape, dtype=torch.uint8, device=x.device)
    dims = [i for i in range(x.ndim) if i != axis]
    if raw.numel():
        _mx[(raw.numel() // n, blocks)](
            x, raw, raw_scale, tuple(x.size(i) for i in dims),
            tuple(x.stride(i) for i in dims), tuple(raw.stride(i) for i in dims),
            tuple(raw_scale.stride(i) for i in dims), x.stride(axis), raw.stride(axis),
            raw_scale.stride(axis), n, blocksize, triton.next_power_of_2(blocksize),
            emax, min_exp, mant, bias, maximum, dst_type, round_mode, enable_fp_fusion=False,
        )
    if dst_type >= 40:
        y = torch.empty((*x.shape[:-1], x.size(-1) // 2), device=x.device, dtype=dtype)
        if y.numel():
            _pack[(triton.cdiv(y.numel(), 128),)](raw, y, y.numel(), 128)
    else:
        y = raw.view(dtype)
    return y, raw_scale.view(torch.float8_e8m0fnu)
