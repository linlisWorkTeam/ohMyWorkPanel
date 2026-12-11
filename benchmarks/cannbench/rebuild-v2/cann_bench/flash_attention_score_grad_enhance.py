import torch
import triton
import triton.language as tl

from ._r2_b_buffers import cast_buffer, sequence_lengths, sequence_view, zero_buffer


@triton.jit
def _pairs(Q, K, V, DY, QR, KR, Bias, Mask, Score, DP, Blocked,
           start, QH: tl.constexpr, GROUP: tl.constexpr, QL: tl.constexpr,
           KL: tl.constexpr, SINK: tl.constexpr, D: tl.constexpr, E: tl.constexpr,
           R: tl.constexpr, views: tl.constexpr, bias: tl.constexpr,
           mask: tl.constexpr, MODE: tl.constexpr, PRE: tl.constexpr,
           NEXT: tl.constexpr, SCALE: tl.constexpr, WORK: tl.constexpr,
           BD: tl.constexpr, BE: tl.constexpr, BR: tl.constexpr):
    row, k = tl.program_id(0), tl.program_id(1)
    q, h = row // QH + start, row % QH
    kh = h // GROUP
    (qo, qs), (ko, ks), (vo, vs), (yo, ys), (qro, qrs), (kro, krs) = views
    is_sink = k < SINK
    i = k - SINK
    kbase = tl.where(is_sink, k * ks[0], ko + i * ks[0])
    vbase = tl.where(is_sink, k * vs[0], vo + i * vs[0])
    j = tl.arange(0, BD)
    qv = tl.load(Q + qo + q * qs[0] + h * qs[1] + j * qs[2], j < D, 0).to(WORK)
    kv = tl.load(K + kbase + kh * ks[1] + j * ks[2], j < D, 0).to(WORK)
    logit = tl.sum(qv * kv, 0)
    if R:
        r = tl.arange(0, BR)
        krbase = tl.where(is_sink, k * krs[0], kro + i * krs[0])
        qr = tl.load(QR + qro + q * qrs[0] + h * qrs[1] + r * qrs[2], r < R, 0).to(WORK)
        kr = tl.load(KR + krbase + kh * krs[1] + r * krs[2], r < R, 0).to(WORK)
        logit += tl.sum(qr * kr, 0)
    logit *= SCALE
    if bias is not None:
        logit += tl.load(Bias + bias[0] + h * bias[1] + q * bias[2] + i * bias[3],
                         ~is_sink, 0).to(WORK)
    if mask is not None:
        blocked = tl.load(Mask + mask[0] + h * mask[1] + q * mask[2] + i * mask[3],
                          ~is_sink, 0) != 0
    elif MODE == 2:
        blocked = i > q
    elif MODE == 3:
        blocked = i > KL - QL + q
    else:
        center = KL - QL + q
        blocked = (i < center - PRE) | (i > center + NEXT)
    blocked &= ~is_sink
    e = tl.arange(0, BE)
    dy = tl.load(DY + yo + q * ys[0] + h * ys[1] + e * ys[2], e < E, 0).to(WORK)
    v = tl.load(V + vbase + kh * vs[1] + e * vs[2], e < E, 0).to(WORK)
    at = row * (KL + SINK) + k
    tl.store(Score + at, tl.where(blocked, -40000.0, logit))
    tl.store(DP + at, tl.sum(dy * v, 0))
    tl.store(Blocked + at, blocked)


@triton.jit
def _normalize(Score, DP, Blocked, BK: tl.constexpr, K: tl.constexpr):
    row = tl.program_id(0)
    j = tl.arange(0, BK)
    at = row * K + j
    score = tl.load(Score + at, j < K, -float('inf'))
    dp = tl.load(DP + at, j < K, 0)
    blocked = tl.load(Blocked + at, j < K, 1) != 0
    weights = tl.exp(score - tl.max(score, 0))
    p = weights / tl.sum(weights, 0)
    ds = tl.where(blocked, 0, p * (dp - tl.sum(p * dp, 0)))
    tl.store(Score + at, p, j < K)
    tl.store(DP + at, ds, j < K)


@triton.jit
def _scatter(Q, K, DY, P, DS, DQ, DK, DV, start,
             QH: tl.constexpr, KH: tl.constexpr, KL: tl.constexpr, SINK: tl.constexpr,
             D: tl.constexpr, E: tl.constexpr, views: tl.constexpr, outputs: tl.constexpr,
             SCALE: tl.constexpr, WORK: tl.constexpr, BD: tl.constexpr, BE: tl.constexpr):
    row, k = tl.program_id(0), tl.program_id(1)
    q, h = row // QH + start, row % QH
    kh = h // (QH // KH)
    (qo, qs), (ko, ks), (yo, ys) = views
    qout, kout = outputs
    is_sink = k < SINK
    token = tl.where(is_sink, k, kout + k - SINK)
    kbase = tl.where(is_sink, k * ks[0], ko + (k - SINK) * ks[0])
    j, e = tl.arange(0, BD), tl.arange(0, BE)
    dq = tl.load(K + kbase + kh * ks[1] + j * ks[2], j < D, 0).to(WORK)
    dk = tl.load(Q + qo + q * qs[0] + h * qs[1] + j * qs[2], j < D, 0).to(WORK)
    dv = tl.load(DY + yo + q * ys[0] + h * ys[1] + e * ys[2], e < E, 0).to(WORK)
    at = row * (KL + SINK) + k
    p = tl.load(P + at)
    ds = tl.load(DS + at) * SCALE
    tl.atomic_add(DQ + ((qout + q) * QH + h) * D + j, ds * dq, j < D, sem='relaxed')
    tl.atomic_add(DK + (token * KH + kh) * D + j, ds * dk, j < D, sem='relaxed')
    tl.atomic_add(DV + (token * KH + kh) * E + e, p * dv, e < E, sem='relaxed')


def _optional_spec(x, batch, q, k):
    if x is None or x.numel() <= 1:
        return None
    if x.ndim < 2 or x.shape[-2] < q or x.shape[-1] < k:
        raise ValueError('attention bias or mask does not cover the actual Q/KV lengths')
    if x.ndim == 2 or x.ndim >= 4:
        offset = (x.shape[-2] - q) * x.stride(-2) + (x.shape[-1] - k) * x.stride(-1)
        if x.ndim >= 4:
            offset += min(batch, x.shape[0] - 1) * x.stride(0)
    else:
        offset = 0
    head = x.stride(-3) if x.ndim >= 3 and x.shape[-3] > 1 else 0
    return offset, head, x.stride(-2), x.stride(-1)


def flash_attention_score_grad_enhance(
    query, key, value, dy, head_num, input_layout='TND', pse=None, padding_mask=None,
    atten_mask=None, softmax_max=None, softmax_sum=None, softmax_in=None, attention_in=None,
    sink_tensor=None, query_rope=None, key_rope=None, scale_value=1.0, scale=None,
    keep_prob=1.0, pre_tokens=(1 << 31) - 1, next_tokens=(1 << 31) - 1, inner_precise=0,
    prefix=None, actual_seq_qlen=None, actual_seq_kvlen=None, sparse_mode=0, sink_num=0,
    pse_type=1, softmaxInLayout='', q_start_idx=None, kv_start_idx=None, **kwargs,
):
    if input_layout not in ('TND', 'BSND') or sparse_mode not in (0, 2, 3, 4) or keep_prob != 1:
        raise ValueError('unsupported attention layout, sparse mode or keep probability')
    h, d = query.shape[-2:]
    hk, e = key.shape[-2], value.shape[-1]
    if h != head_num or h % hk or key.shape[:-1] != value.shape[:-1]:
        raise ValueError('inconsistent attention head or KV shapes')
    r = query_rope.shape[-1] if query_rope is not None and query_rope.numel() else 0
    if bool(r) != bool(key_rope is not None and key_rope.numel()):
        raise ValueError('query_rope and key_rope must be paired')
    packed = input_layout == 'TND'
    sink = int(sink_num or 0) * 64 if packed else 0
    qt, kt = query.shape[-3], key.shape[-3]
    if sink < 0 or sink >= kt:
        raise ValueError('sink rows must leave ordinary KV rows')
    batch = 1 if packed else query.shape[0]
    q_lens = sequence_lengths(actual_seq_qlen, qt, batch, packed)
    k_lens = sequence_lengths(actual_seq_kvlen, kt - sink, len(q_lens), packed)
    if len(q_lens) != len(k_lens):
        raise ValueError('Q and KV must have the same number of sequences')
    native = query.device.type == 'npu'
    dtype = torch.float32 if native else torch.float64
    work = tl.float32 if native else tl.float64
    out = tuple(zero_buffer(x, x.shape, dtype) for x in (query, key, value))
    query_rope = query_rope if r else query
    key_rope = key_rope if r else key
    qoff, koff = 0, sink
    for b, (ql, kl) in enumerate(zip(q_lens, k_lens)):
        qv, kv, vv, yv, qrv, krv = (
            sequence_view(x, packed, b, offset, 3)
            for x, offset in zip((query, key, value, dy, query_rope, key_rope),
                                 (qoff, koff, koff, qoff, qoff, koff)))
        bias = _optional_spec(pse, b, ql, kl)
        mask = _optional_spec(atten_mask, b, ql, kl) if sparse_mode == 0 else None
        for start in range(0, ql, 16):
            rows = min(16, ql - start) * h
            count = kl + sink
            score = torch.empty((rows, count), dtype=dtype, device=query.device)
            dp = torch.empty_like(score)
            blocked = torch.empty(score.shape, dtype=torch.int8, device=query.device)
            factor = scale_value if scale is None else scale
            _pairs[(rows, count)](query, key, value, dy, query_rope, key_rope,
                pse if bias is not None else query, atten_mask if mask is not None else query,
                score, dp, blocked, start, h, h // hk, ql, kl, sink, d, e, r,
                (qv, kv, vv, yv, qrv, krv), bias, mask, sparse_mode, pre_tokens,
                next_tokens, factor, work, triton.next_power_of_2(d), triton.next_power_of_2(e),
                triton.next_power_of_2(max(1, r)), enable_fp_fusion=False)
            _normalize[(rows,)](score, dp, blocked, triton.next_power_of_2(count), count,
                                enable_fp_fusion=False)
            _scatter[(rows, count)](query, key, dy, score, dp, *out, start, h, hk, kl, sink,
                d, e, (qv, kv, yv), (qoff if packed else b * qt, koff if packed else b * kt),
                factor, work, triton.next_power_of_2(d), triton.next_power_of_2(e))
        qoff += ql
        koff += kl
    return tuple(cast_buffer(y, x.dtype) for x, y in zip((query, key, value), out))
