import math

import torch
import triton
import triton.language as tl


@triton.jit
def _aggregate(V, X, W, G, Y, N: tl.constexpr, T: tl.constexpr, D: tl.constexpr,
               vs: tl.constexpr, xs: tl.constexpr, ws: tl.constexpr, gs: tl.constexpr,
               alpha: tl.constexpr, eps: tl.constexpr, temperature: tl.constexpr,
               BN: tl.constexpr, BD: tl.constexpr):
    row = tl.program_id(0)
    b, t = row // T, row % T
    n = tl.arange(0, BN)
    d = tl.arange(0, BD)
    v = tl.load(V + n[:, None] * vs[0] + b * vs[1] + t * vs[2] + d[None, :] * vs[3],
                (n[:, None] < N) & (d[None, :] < D), 0).to(tl.float32)
    w = tl.load(W + d * ws, d < D, 0).to(tl.float32)
    g = tl.load(G + d * gs, d < D, 0).to(tl.float32)
    rms = tl.sqrt(tl.sum(v * v, 1) / D + eps)
    score = tl.sum(v / rms[:, None] * g[None, :] * w[None, :], 1) * temperature
    score = tl.where(n < N, score, -float('inf'))
    p = tl.exp(score - tl.max(score, 0))
    agg = tl.sum(p[:, None] / tl.sum(p, 0) * v, 0)
    x = tl.load(X + b * xs[0] + t * xs[1] + d * xs[2], d < D, 0).to(tl.float32)
    tl.store(Y + row * D + d, (1.0 - alpha) * x + alpha * agg, d < D)


def attention_residual(v_stack, x, w, gamma, alpha, epsilon=1e-6):
    n, b, t, d = v_stack.shape
    assert n >= 2 and x.shape == (b, t, d)
    assert w.shape == gamma.shape == (d,)
    assert 0.05 <= alpha <= 0.95 and 1e-8 <= epsilon <= 1e-3
    out = torch.empty(x.shape, dtype=x.dtype, device=x.device)
    if out.numel():
        _aggregate[(b * t,)](
            v_stack, x, w, gamma, out, n, t, d, v_stack.stride(), x.stride(),
            w.stride(0), gamma.stride(0), alpha, epsilon, 1 / math.sqrt(d),
            triton.next_power_of_2(n), triton.next_power_of_2(d), enable_fp_fusion=False)
    return out
