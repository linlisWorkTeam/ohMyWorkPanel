import torch
import triton
import triton.language as tl


@triton.jit
def _step(X, Wi, Wh, Bi, Bh, H, C, Z, NextC, t, initial: tl.constexpr,
          W: tl.constexpr, U: tl.constexpr, P: tl.constexpr,
          xs: tl.constexpr, wi: tl.constexpr, wh: tl.constexpr,
          bi: tl.constexpr, bh: tl.constexpr, hs: tl.constexpr, cs: tl.constexpr,
          ho: tl.constexpr, co: tl.constexpr, HAS_H: tl.constexpr, HAS_C: tl.constexpr,
          BIAS: tl.constexpr, BW: tl.constexpr, BP: tl.constexpr):
    row = tl.program_id(0)
    b, h = row // U, row % U
    j = tl.arange(0, BW)
    k = tl.arange(0, BP)
    x = tl.load(X + t * xs[0] + b * xs[1] + j * xs[2], j < W, 0).to(tl.float32)
    if initial:
        if HAS_H:
            prev = tl.load(H + ho + b * hs[0] + k * hs[1], k < P, 0).to(tl.float32)
        else:
            prev = tl.full((BP,), 0, tl.float32)
        if HAS_C:
            cell = tl.load(C + co + b * cs[0] + h * cs[1]).to(tl.float32)
        else:
            cell = 0.0
    else:
        prev = tl.load(H + b * P + k, k < P, 0).to(tl.float32)
        cell = tl.load(C + row).to(tl.float32)
    gate = tl.arange(0, 4) * U + h
    wx = tl.load(Wi + gate[:, None] * wi[0] + j[None, :] * wi[1], j[None, :] < W, 0).to(tl.float32)
    wp = tl.load(Wh + gate[:, None] * wh[0] + k[None, :] * wh[1], k[None, :] < P, 0).to(tl.float32)
    activation = tl.sum(wx * x[None, :], 1) + tl.sum(wp * prev[None, :], 1)
    if BIAS:
        activation += tl.load(Bi + gate * bi).to(tl.float32) + tl.load(Bh + gate * bh).to(tl.float32)
    ig = 1 / (1 + tl.exp(-tl.sum(tl.where(gate == h, activation, 0), 0)))
    fg = 1 / (1 + tl.exp(-tl.sum(tl.where(gate == U + h, activation, 0), 0)))
    gg = 2 / (1 + tl.exp(-2 * tl.sum(tl.where(gate == 2 * U + h, activation, 0), 0))) - 1
    og = 1 / (1 + tl.exp(-tl.sum(tl.where(gate == 3 * U + h, activation, 0), 0)))
    cell = fg * cell + ig * gg
    tl.store(NextC + row, cell)
    tl.store(Z + row, og * (2 / (1 + tl.exp(-2 * cell)) - 1))


@triton.jit
def _emit(Z, Wr, H, C, Y, HN, CN, t, last: tl.constexpr, B: tl.constexpr,
          DIR: tl.constexpr, STAGE: tl.constexpr,
          U: tl.constexpr, P: tl.constexpr, ys: tl.constexpr, ws: tl.constexpr,
          PROJECT: tl.constexpr, BU: tl.constexpr):
    b, col = tl.program_id(0), tl.program_id(1)
    if col < P:
        if PROJECT:
            u = tl.arange(0, BU)
            z = tl.load(Z + b * U + u, u < U, 0)
            w = tl.load(Wr + col * ws[0] + u * ws[1], u < U, 0).to(tl.float32)
            value = tl.sum(z * w, 0)
        else:
            value = tl.load(Z + b * U + col)
        tl.store(H + b * P + col, value)
        tl.store(Y + t * ys[0] + b * ys[1] + DIR * P + col, value)
        if last:
            tl.store(HN + (STAGE * B + b) * P + col, value)
    if last and col < U:
        tl.store(CN + (STAGE * B + b) * U + col, tl.load(C + b * U + col))


def lstm(x, weight_ih, weight_hh, inputSize, hiddenSize, numLayers=1,
         bias=True, batchFirst=False, dropout=0.0, bidirectional=False,
         projSize=0, bias_ih=None, bias_hh=None, weight_hr=None, h0=None, c0=None):
    if projSize > 0 and weight_hr is None:
        raise ValueError('projection requires weight_hr')
    if not 0 <= dropout <= 1 or min(inputSize, hiddenSize, numLayers) <= 0 or not 0 <= projSize < hiddenSize:
        raise ValueError('invalid LSTM configuration')
    seq, batch, width = (x.shape[1], x.shape[0], x.shape[2]) if batchFirst else x.shape
    if width != inputSize or seq <= 0:
        raise ValueError('invalid input dimensions')
    if bias and (bias_ih is None or bias_hh is None):
        raise ValueError('deterministic bias values require both bias lists')
    p, u = projSize or hiddenSize, hiddenSize
    directions = 2 if bidirectional else 1
    stages = numLayers * directions
    if h0 is not None and h0.shape != (stages, batch, p):
        raise ValueError('invalid initial hidden state shape')
    if c0 is not None and c0.shape != (stages, batch, u):
        raise ValueError('invalid initial cell state shape')
    for idx in range(stages):
        inp = inputSize if idx < directions else directions * p
        required = [(weight_ih, (4 * u, inp)), (weight_hh, (4 * u, p))]
        if bias:
            required.extend(((bias_ih, (4 * u,)), (bias_hh, (4 * u,))))
        if projSize:
            required.append((weight_hr, (p, u)))
        for tensors, shape in required:
            if len(tensors) <= idx or tensors[idx].ndim != len(shape) or any(
                actual < needed for actual, needed in zip(tensors[idx].shape, shape)
            ):
                raise ValueError(f'invalid weight shape for layer/direction {idx}')

    def alloc(shape, dtype=torch.float32):
        return torch.empty(shape, device=x.device, dtype=dtype)

    hn = alloc((numLayers * directions, batch, p), x.dtype)
    cn = alloc((numLayers * directions, batch, u), x.dtype)
    current = x
    for layer in range(numLayers):
        features = directions * p
        dtype = x.dtype if layer == numLayers - 1 else torch.float32
        if batchFirst:
            y = torch.empty_strided((batch, seq, features), (features, batch * features, 1),
                                    dtype=dtype, device=x.device)
        else:
            y = alloc((seq, batch, features), dtype)
        xs = current.stride()
        ys = y.stride()
        if batchFirst:
            xs, ys = (xs[1], xs[0], xs[2]), (ys[1], ys[0], ys[2])
        for direction in range(directions):
            idx = layer * directions + direction
            wi, wh = weight_ih[idx], weight_hh[idx]
            bi, bh = (bias_ih[idx], bias_hh[idx]) if bias else (x, x)
            wr = weight_hr[idx] if projSize else x
            h, z, cell, next_cell = (alloc((batch, p)), alloc((batch, u)),
                                      alloc((batch, u)), alloc((batch, u)))
            for step in range(seq):
                t = seq - 1 - step if direction else step
                initial = step == 0
                h_in = h0 if initial and h0 is not None else h
                c_in = c0 if initial and c0 is not None else cell
                if batch:
                    _step[(batch * u,)](current, wi, wh, bi, bh, h_in, c_in, z, next_cell,
                        t, initial, current.shape[-1], u, p, xs, wi.stride(), wh.stride(),
                        bi.stride(0), bh.stride(0), (h_in.stride(-2), h_in.stride(-1)),
                        (c_in.stride(-2), c_in.stride(-1)),
                        idx * h0.stride(0) if h0 is not None else 0,
                        idx * c0.stride(0) if c0 is not None else 0,
                        h0 is not None, c0 is not None, bias,
                        triton.next_power_of_2(current.shape[-1]), triton.next_power_of_2(p),
                        enable_fp_fusion=False)
                    _emit[(batch, max(p, u))](z, wr, h, next_cell, y, hn, cn,
                        t, step == seq - 1, batch, direction, idx, u, p,
                        ys, wr.stride(), projSize > 0, triton.next_power_of_2(u),
                        enable_fp_fusion=False)
                cell, next_cell = next_cell, cell
        current = y
    return current, hn, cn
