import torch
import triton
import triton.language as tl

from ._r2_b_matrix import matmul, row_transform, spec, transpose


@triton.jit
def _combine(A, B, C, Out, N: tl.constexpr, MODE: tl.constexpr,
             COEFF_A: tl.constexpr, COEFF_B: tl.constexpr):
    i = tl.program_id(0) * 256 + tl.arange(0, 256)
    a = tl.load(A + i, i < N, 0)
    b = tl.load(B + i, i < N, 0)
    if MODE == 0:
        result = a * (1 / (1 + tl.exp(-a))) * b
    elif MODE == 1 or MODE == 2:
        c = tl.load(C + i, i < N, 0)
        sig = 1 / (1 + tl.exp(-a))
        if MODE == 1:
            result = c * b * (sig * (1 + a * (1 - sig)))
        else:
            result = c * (a * sig)
    else:
        result = COEFF_A * a + COEFF_B * b
    tl.store(Out + i, result, i < N)


@triton.jit
def _error(V, LR, O, START: tl.constexpr, T: tl.constexpr, H: tl.constexpr,
           D: tl.constexpr, vs: tl.constexpr, ls: tl.constexpr, BD: tl.constexpr,
           WORK: tl.constexpr):
    row = tl.program_id(0)
    b, h, t = row // (T * H), row // T % H, row % T
    j = tl.arange(0, BD)
    v = tl.load(V + b * vs[0] + (START + t) * vs[1] + h * vs[2] + j * vs[3],
                j < D, 0).to(WORK)
    lr = tl.load(LR + b * ls[0] + (START + t) * ls[1] + h * ls[2]).to(WORK)
    tl.store(O + row * D + j, -lr * v, j < D)


@triton.jit
def _emit(X, Y, H: tl.constexpr, T: tl.constexpr, D: tl.constexpr, L: tl.constexpr,
          START: tl.constexpr, BD: tl.constexpr):
    row = tl.program_id(0)
    b, h, t = row // (T * H), row // T % H, row % T
    j = tl.arange(0, BD)
    x = tl.load(X + row * D + j, j < D, 0)
    tl.store(Y + ((b * L + t + START) * H + h) * D + j, x, j < D)


@triton.jit
def _norm_matrix(X, O, N: tl.constexpr, WORK: tl.constexpr):
    batch = tl.program_id(0)
    ix = tl.arange(0, 256)
    squares = tl.full((256,), 0, WORK)
    for tile in range(tl.cdiv(N, 256)):
        i = tile * 256 + ix
        x = tl.load(X + batch * N + i, i < N, 0)
        squares += x * x
    denom = tl.sqrt(tl.sum(squares, 0)) + 1e-7
    for tile in range(tl.cdiv(N, 256)):
        i = tile * 256 + ix
        x = tl.load(X + batch * N + i, i < N, 0)
        tl.store(O + batch * N + i, x / denom, i < N)


def lact_ttt_chunk(q, k, v, w1, w2, w3, lr, chunk_size=2048,
                   use_muon=False, update_first=False):
    if chunk_size <= 0:
        raise ValueError('chunk_size must be positive')
    b, length, h, d = q.shape
    dtype = torch.float64 if q.dtype == torch.float64 else torch.float32
    work = tl.float64 if dtype == torch.float64 else tl.float32
    output = torch.empty(q.shape, dtype=q.dtype, device=q.device)

    def tokens(x, start, end):
        s = x.stride()
        return row_transform(spec(x, (b, h, end - start, d), (s[0], s[2], s[1], s[3]),
                                  start * s[1]), dtype, 2)

    def mm(a, b_view):
        return matmul(a, b_view, dtype)

    def combine(a, b_view, mode, c=None, coeff_a=1.0, coeff_b=1.0):
        out = torch.empty(a[1], dtype=dtype, device=q.device)
        if out.numel():
            _combine[(triton.cdiv(out.numel(), 256),)](
                a[0], b_view[0], a[0] if c is None else c[0], out, out.numel(), mode,
                coeff_a, coeff_b, enable_fp_fusion=False)
        return spec(out)

    def muon(g):
        _, shape, _, _ = g
        x = torch.empty(shape, dtype=dtype, device=q.device)
        if x.numel():
            _norm_matrix[(b * h,)](g[0], x, shape[-2] * shape[-1], work, enable_fp_fusion=False)
        x = spec(x)
        flipped = shape[-2] > shape[-1]
        if flipped:
            x = row_transform(transpose(x), dtype)
        for _ in range(5):
            a = mm(x, transpose(x))
            poly = combine(a, mm(a, a), 3, coeff_a=-4.7750, coeff_b=2.0315)
            x = combine(x, mm(poly, x), 3, coeff_a=3.4445)
        return row_transform(transpose(x), dtype) if flipped else x

    def hidden(x, weights):
        a = mm(x, transpose(weights[0]))
        c = mm(x, transpose(weights[2]))
        return a, c, combine(a, c, 0)

    def update(start, end, weights):
        x = tokens(k, start, end)
        a, c, activation = hidden(x, weights)
        t = end - start
        error = torch.empty((b, h, t, d), dtype=dtype, device=q.device)
        if error.numel():
            _error[(b * h * t,)](v, lr, error, start, t, h, d, v.stride(), lr.stride(),
                                   triton.next_power_of_2(d), work)
        error = spec(error)
        upstream = mm(error, weights[1])
        gradients = (mm(transpose(combine(a, c, 1, upstream)), x),
                     mm(transpose(error), activation),
                     mm(transpose(combine(a, c, 2, upstream)), x))
        return tuple(row_transform(combine(w, muon(g) if use_muon else g, 3, coeff_b=-1), dtype, 2)
                     for w, g in zip(weights, gradients))

    weights = tuple(row_transform(spec(w), dtype) for w in (w1, w2, w3))
    for start in range(0, length, chunk_size):
        end = min(length, start + chunk_size)
        if update_first:
            weights = update(start, end, weights)
        _, _, activation = hidden(tokens(q, start, end), weights)
        y, _, _, _ = mm(activation, transpose(weights[1]))
        if y.numel():
            _emit[(b * h * (end - start),)](y, output, h, end - start, d, length,
                                            start, triton.next_power_of_2(d))
        if not update_first:
            weights = update(start, end, weights)
    final = tuple(row_transform(w, q.dtype, work_dtype=dtype)[0] for w in weights)
    return output, *final
