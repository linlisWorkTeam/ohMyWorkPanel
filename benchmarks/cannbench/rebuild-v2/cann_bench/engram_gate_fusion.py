import torch
import triton
import triton.language as tl

from ._r2_a_quant import cast_float


@triton.jit
def _rms(x, valid, n: tl.constexpr, eps: tl.constexpr):
    return tl.div_rn(x, tl.sqrt_rn(tl.sum(tl.where(valid, x * x, 0), 0) / n + eps))


@triton.jit
def _gate(K, Q, V, A, B, C, VG, NORM, KS: tl.constexpr, QS: tl.constexpr,
          VS: tl.constexpr, AS: tl.constexpr, BS: tl.constexpr, CS: tl.constexpr,
          L: tl.constexpr, HC: tl.constexpr, D: tl.constexpr, T: tl.constexpr,
          EPS: tl.constexpr):
    row = tl.program_id(0)
    batch, token, head = row // (L * HC), row // HC % L, row % HC
    d = tl.arange(0, T)
    k = tl.load(K + batch * KS[0] + token * KS[1] + head * KS[2] + d * KS[3],
                d < D, 0).to(tl.float32)
    q = tl.load(Q + batch * QS[0] + token * QS[1] + head * QS[2] + d * QS[3],
                d < D, 0).to(tl.float32)
    a = tl.load(A + head * AS[0] + d * AS[1], d < D, 0).to(tl.float32)
    b = tl.load(B + head * BS[0] + d * BS[1], d < D, 0).to(tl.float32)
    raw = tl.sum((_rms(k, d < D, D, EPS) * a) * (_rms(q, d < D, D, EPS) * b), 0)
    raw /= tl.sqrt(tl.full((), D, tl.float32))
    sign = (raw > 0).to(tl.float32) - (raw < 0).to(tl.float32)
    gate = tl.sigmoid(tl.sqrt(tl.maximum(tl.abs(raw), 1e-6)) * sign)
    gate = tl.where(raw == raw, gate, raw)
    value = tl.load(V + batch * VS[0] + token * VS[1] + d * VS[2], d < D, 0)
    gated = gate * value.to(tl.float32)
    c = tl.load(C + head * CS[0] + d * CS[1], d < D, 0)
    tl.store(VG + row * D + d, gated, d < D)
    tl.store(NORM + row * D + d, _rms(gated, d < D, D, EPS) * c, d < D)


@triton.jit
def _history(NORM, STATE, batch, channel, time, L: tl.constexpr, C: tl.constexpr,
             S: tl.constexpr, SS: tl.constexpr, HAS_STATE: tl.constexpr):
    value = tl.load(NORM + (batch * L + time) * C + channel, time >= 0, 0)
    if HAS_STATE:
        old = tl.load(STATE + batch * SS[0] + channel * SS[1] + (time + S) * SS[2],
                      time < 0, 0)
        value = tl.where(time < 0, old.to(tl.float32), value)
    return value


@triton.jit
def _conv(NORM, VG, STATE, W, Y, OUT, L: tl.constexpr, C: tl.constexpr,
          K: tl.constexpr, S: tl.constexpr, DILATION: tl.constexpr,
          SS: tl.constexpr, WS: tl.constexpr, HAS_STATE: tl.constexpr,
          WRITE_STATE: tl.constexpr):
    i = tl.program_id(0)
    if WRITE_STATE:
        batch, channel, time = i // (C * S), i // S % C, i % S + L - S
        value = _history(NORM, STATE, batch, channel, time, L, C, S, SS, HAS_STATE)
        tl.store(OUT + i, cast_float(value, OUT.dtype.element_ty))
    else:
        batch, time, channel = i // (L * C), i // C % L, i % C
        acc = 0.0
        for k in range(K):
            v = _history(NORM, STATE, batch, channel, time - S + k * DILATION,
                         L, C, S, SS, HAS_STATE)
            w = tl.load(W + channel * WS[0] + k * WS[-1]).to(tl.float32)
            acc += v * w
        tl.store(Y + i, cast_float(tl.load(VG + i) + acc * tl.sigmoid(acc), Y.dtype.element_ty))


def engram_gate_fusion(keys, hidden_states, value, norm1_weight, norm2_weight,
                       conv_norm_weight, conv_weight, conv_state=None, hc_mult=4,
                       hidden_size=1024, kernel_size=4, dilation=3, norm_eps=1e-5):
    b, length, hc, d = keys.shape
    assert hc == hc_mult and d == hidden_size
    channels, state_len = hc * d, (kernel_size - 1) * dilation
    y = torch.empty(keys.shape, device=keys.device, dtype=keys.dtype)
    state = torch.empty((b, channels, state_len), device=keys.device, dtype=keys.dtype)
    gated = torch.empty(keys.shape, device=keys.device, dtype=torch.float32)
    normed = torch.empty_like(gated)
    if y.numel():
        _gate[(b * length * hc,)](
            keys, hidden_states, value, norm1_weight, norm2_weight, conv_norm_weight,
            gated, normed, keys.stride(), hidden_states.stride(), value.stride(),
            norm1_weight.stride(), norm2_weight.stride(), conv_norm_weight.stride(),
            length, hc, d, triton.next_power_of_2(d), norm_eps, enable_fp_fusion=False,
        )
    for output, write_state in ((y, False), (state, True)):
        if output.numel():
            _conv[(output.numel(),)](
                normed, gated, conv_state, conv_weight, y, state, length, channels,
                kernel_size, state_len, dilation, conv_state.stride() if conv_state is not None else (),
                conv_weight.stride(), conv_state is not None, write_state,
                enable_fp_fusion=False,
            )
    return y, state
