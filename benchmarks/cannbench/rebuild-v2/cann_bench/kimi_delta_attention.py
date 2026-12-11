import math

import torch
import triton
import triton.language as tl


@triton.jit
def _delta(Q, K, V, G, Beta, Init, Y, Final, T: tl.constexpr, H: tl.constexpr,
           DK: tl.constexpr, DV: tl.constexpr, strides: tl.constexpr,
           norm: tl.constexpr, scale: tl.constexpr, work: tl.constexpr, BK: tl.constexpr):
    b, h, col = tl.program_id(0), tl.program_id(1), tl.program_id(2)
    qs, ks, vs, gs, bs, ss = strides
    d = tl.arange(0, BK)
    state = tl.load(Init + b * ss[0] + h * ss[1] + d * ss[2] + col * ss[3],
                    d < DK, 0).to(work)
    for t in range(T):
        q = tl.load(Q + b * qs[0] + t * qs[1] + h * qs[2] + d * qs[3], d < DK, 0).to(work)
        k = tl.load(K + b * ks[0] + t * ks[1] + h * ks[2] + d * ks[3], d < DK, 0).to(work)
        v = tl.load(V + b * vs[0] + t * vs[1] + h * vs[2] + col * vs[3]).to(work)
        g = tl.load(G + b * gs[0] + t * gs[1] + h * gs[2] + d * gs[3], d < DK, 0).to(work)
        beta = tl.load(Beta + b * bs[0] + t * bs[1] + h * bs[2]).to(work)
        if norm:
            q = q * tl.rsqrt(tl.sum(q * q, 0) + 1e-6)
            k = k * tl.rsqrt(tl.sum(k * k, 0) + 1e-6)
        q = q * scale
        faded = state * tl.exp(g)
        error = (v - tl.sum(tl.where(d < DK, faded * k, 0), 0)) * beta
        state = faded + k * error
        result = tl.sum(tl.where(d < DK, state * q, 0), 0)
        tl.store(Y + ((b * T + t) * H + h) * DV + col, result)
    tl.store(Final + ((b * H + h) * DK + d) * DV + col, state, d < DK)


def kimi_delta_attention(q, k, v, g, beta, initial_state, use_qk_l2norm=True,
                         scaleValue=-1.0):
    if q.ndim != 4 or min(q.shape) <= 0:
        raise ValueError('q must have nonempty shape [B,T,H,Dk]')
    b, t, h, dk = q.shape
    if k.shape != q.shape or g.shape != q.shape:
        raise ValueError('k and g must match q')
    if v.ndim != 4 or v.shape[:3] != (b, t, h) or v.shape[-1] <= 0:
        raise ValueError('v must have shape [B,T,H,Dv]')
    dv = v.shape[-1]
    if beta.shape != (b, t, h) or initial_state.shape != (b, h, dk, dv):
        raise ValueError('invalid beta or initial state shape')
    if q.dtype not in (torch.float16, torch.bfloat16, torch.float32, torch.float64) or q.dtype != k.dtype or q.dtype != v.dtype:
        raise TypeError('q, k and v must share floating dtype')
    if any(x.dtype not in (torch.float32, torch.float64) for x in (g, beta, initial_state)):
        raise TypeError('g, beta and initial_state must use FP32 or FP64')
    inputs = (q, k, v, g, beta, initial_state)
    if any(x.device != q.device for x in inputs):
        raise ValueError('inputs must share a device')
    if not isinstance(use_qk_l2norm, bool) or isinstance(scaleValue, bool) or not isinstance(scaleValue, (int, float)):
        raise TypeError('invalid normalization or scale type')
    if not math.isfinite(scaleValue):
        raise ValueError('scaleValue must be finite')
    fp64 = q.dtype == torch.float64
    y = torch.empty(v.shape, dtype=q.dtype, device=q.device)
    final = torch.empty(initial_state.shape, dtype=torch.float64 if fp64 else torch.float32, device=q.device)
    _delta[(b, h, dv)](*inputs, y, final, t, h, dk, dv, tuple(x.stride() for x in inputs),
                        use_qk_l2norm, dk ** -0.5 if scaleValue <= 0 else scaleValue,
                        tl.float64 if fp64 else tl.float32, triton.next_power_of_2(dk),
                        enable_fp_fusion=False)
    return y, final
