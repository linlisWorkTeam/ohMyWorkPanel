import math

import torch
import triton
import triton.language as tl


@triton.jit
def _compressed(Q, C, W, I, Sink, O, strides: tl.constexpr, S: tl.constexpr,
                H: tl.constexpr, D: tl.constexpr, NC: tl.constexpr, K: tl.constexpr,
                START: tl.constexpr, ORIGIN: tl.constexpr, SCALE: tl.constexpr,
                WORK: tl.constexpr, BD: tl.constexpr):
    row = tl.program_id(0)
    b, s, h = row // (S * H), row // H % S, row % H
    qs, cs, ws, ids, ss = strides
    d = tl.arange(0, BD)
    q = tl.load(Q + b * qs[0] + s * qs[1] + h * qs[2] + d * qs[3], d < D, 0).to(WORK)
    maximum = tl.load(Sink + h * ss).to(WORK)
    denominator = tl.full((), 1, WORK)
    result = tl.full((BD,), 0, WORK)
    pos = START + s
    for tile in range(tl.cdiv(128 + K, 16)):
        j = tile * 16 + tl.arange(0, 16)
        raw_pos = pos - 127 + j
        raw = (j < 128) & (raw_pos >= 0)
        comp = (j >= 128) & (j < 128 + K)
        index = tl.load(I + b * ids[0] + s * ids[1] + (j - 128) * ids[2], comp, -1).to(tl.int64)
        good = comp & (index >= 0) & (index < NC) & ((index + 1) * 4 <= pos + 1)
        window = tl.load(W + b * ws[0] + (raw_pos[:, None] - ORIGIN) * ws[1] + d[None, :] * ws[2],
                         raw[:, None] & (d[None, :] < D), 0).to(WORK)
        entry = window
        if NC:
            compressed = tl.load(C + b * cs[0] + tl.minimum(tl.maximum(index, 0), NC - 1)[:, None] * cs[1]
                                 + d[None, :] * cs[2], comp[:, None] & (d[None, :] < D), 0).to(WORK)
            entry = tl.where(comp[:, None], compressed, window)
        score = tl.where(raw | good, tl.sum(entry * q[None, :], 1) * SCALE, -float('inf'))
        updated = tl.maximum(maximum, tl.max(score, 0))
        center = tl.where(updated == -float('inf'), 0, updated)
        carry = tl.exp(maximum - center)
        p = tl.exp(score - center)
        result = result * carry + tl.sum(p[:, None] * entry, 0)
        denominator = denominator * carry + tl.sum(p, 0)
        maximum = updated
    tl.store(O + row * D + d, result / denominator, d < D)


def compressed_sparse_attention_core(query, compressed_kv, window_kv,
                                     compressed_indices, attn_sink, query_start=0,
                                     scaleValue=-1.0):
    if isinstance(query_start, bool) or not isinstance(query_start, int):
        raise TypeError('query_start must be an integer')
    if query.ndim != 4 or min(query.shape) < 1 or query_start < 0:
        raise ValueError('invalid query shape or start')
    b, s, h, d = query.shape
    origin = max(0, query_start - 127)
    nc = (query_start + s) // 4
    if window_kv.shape != (b, query_start + s - origin, d) or compressed_kv.shape != (b, nc, d):
        raise ValueError('invalid window or compressed KV shape')
    if compressed_indices.ndim != 3 or compressed_indices.shape[:2] != (b, s) or compressed_indices.shape[-1] < 1:
        raise ValueError('invalid compressed index shape')
    if compressed_indices.dtype not in (torch.int32, torch.int64) or attn_sink.shape != (h,):
        raise ValueError('invalid index dtype or sink shape')
    if query.dtype not in (torch.float16, torch.bfloat16, torch.float32, torch.float64) or compressed_kv.dtype != query.dtype or window_kv.dtype != query.dtype:
        raise TypeError('query and KV must share floating dtype')
    if attn_sink.dtype not in (torch.float32, torch.float64):
        raise TypeError('sink must be FP32 or FP64')
    if isinstance(scaleValue, bool) or not isinstance(scaleValue, (int, float)) or not math.isfinite(scaleValue):
        raise ValueError('scaleValue must be finite')
    inputs = (query, compressed_kv, window_kv, compressed_indices, attn_sink)
    if any(x.device != query.device for x in inputs):
        raise ValueError('inputs must share a device')
    out = torch.empty(query.shape, device=query.device, dtype=query.dtype)
    _compressed[(b * s * h,)](*inputs, out,
        tuple(x.stride() for x in inputs[:-1]) + (attn_sink.stride(0),),
        s, h, d, nc, compressed_indices.shape[-1], query_start, origin,
        d ** -0.5 if scaleValue <= 0 else scaleValue,
        tl.float64 if query.dtype == torch.float64 else tl.float32,
        triton.next_power_of_2(d), enable_fp_fusion=False)
    return out
