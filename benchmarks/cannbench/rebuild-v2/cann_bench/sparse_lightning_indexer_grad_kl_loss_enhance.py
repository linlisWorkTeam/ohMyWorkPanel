import torch
import triton
import triton.language as tl

from ._r2_b_buffers import cast_buffer, sequence_lengths, sequence_view, zero_buffer


@triton.jit
def _dots(Q, K, I, Dot, start, H: tl.constexpr, GROUP: tl.constexpr, SLOTS: tl.constexpr,
          QL: tl.constexpr, KL: tl.constexpr, D: tl.constexpr, VIEWS: tl.constexpr,
          TARGET: tl.constexpr, CAUSAL: tl.constexpr, SCALE: tl.constexpr,
          WORK: tl.constexpr, BD: tl.constexpr):
    row, head, slot = tl.program_id(0), tl.program_id(1), tl.program_id(2)
    q, kh = row // H + start, row % H
    (qo, qs), (ko, ks), (io, ids) = VIEWS
    idx = tl.load(I + io + q * ids[0] + kh * ids[1] + slot * ids[2]).to(tl.int64)
    valid = (idx >= 0) & (idx < KL)
    d = tl.arange(0, BD)
    a = tl.load(Q + qo + q * qs[0] + (kh * GROUP + head) * qs[1] + d * qs[2], d < D, 0).to(WORK)
    b = tl.load(K + ko + idx * ks[0] + kh * ks[1] + d * ks[2], valid & (d < D), 0).to(WORK)
    dot = tl.sum(a * b, 0)
    if TARGET:
        dot *= SCALE
        if CAUSAL:
            dot = tl.where(idx > KL - QL + q, -40000.0, dot)
        dot = tl.where(valid, dot, -float('inf'))
    tl.store(Dot + (row * GROUP + head) * SLOTS + slot, dot)


@triton.jit
def _target(Dot, SLOTS: tl.constexpr, BS: tl.constexpr):
    row = tl.program_id(0)
    j = tl.arange(0, BS)
    x = tl.load(Dot + row * SLOTS + j, j < SLOTS, -float('inf'))
    m = tl.max(x, 0)
    p = tl.exp(x - tl.where(m == -float('inf'), 0, m))
    sum_p = tl.sum(p, 0)
    tl.store(Dot + row * SLOTS + j, p / tl.where(sum_p == 0, 1, sum_p), j < SLOTS)


@triton.jit
def _loss(P, Dot, W, I, DS, DW, LossRows, start, H: tl.constexpr, QG: tl.constexpr,
          IG: tl.constexpr, KL: tl.constexpr, SLOTS: tl.constexpr, VIEWS: tl.constexpr,
          OUT: tl.constexpr, WORK: tl.constexpr, BS: tl.constexpr):
    row = tl.program_id(0)
    q, kh = row // H + start, row % H
    (wo, ws), (io, ids) = VIEWS
    j = tl.arange(0, BS)
    index = tl.load(I + io + q * ids[0] + kh * ids[1] + j * ids[2], j < SLOTS, -1)
    valid = (index >= 0) & (index < KL)
    p = tl.full((BS,), 0, WORK)
    for head in range(QG):
        p += tl.load(P + (row * QG + head) * SLOTS + j, j < SLOTS, 0)
    p = p / QG
    importance = tl.full((BS,), 0, WORK)
    for head in range(IG):
        dots = tl.load(Dot + (row * IG + head) * SLOTS + j, j < SLOTS, 0)
        w = tl.load(W + wo + q * ws[0] + (kh * IG + head) * ws[1]).to(WORK)
        importance += tl.maximum(dots, 0) * w
    importance = tl.where(valid, importance, -float('inf'))
    m = tl.max(importance, 0)
    exp = tl.exp(importance - tl.where(m == -float('inf'), 0, m))
    pred = exp / tl.where(m == -float('inf'), 1, tl.sum(exp, 0))
    p_safe = tl.maximum(p, 1e-8)
    pred_safe = tl.maximum(pred, 1e-8)
    loss = tl.sum(tl.where(valid, p_safe * (tl.log(p_safe) - tl.log(pred_safe)), 0), 0)
    tl.store(LossRows + row, loss)
    active = tl.where(valid & (pred >= 1e-8), p_safe, 0)
    ds = pred * tl.sum(active, 0) - active
    tl.store(DS + row * SLOTS + j, ds, j < SLOTS)
    for head in range(IG):
        dots = tl.load(Dot + (row * IG + head) * SLOTS + j, j < SLOTS, 0)
        diff = tl.sum(tl.where(valid, tl.maximum(dots, 0) * ds, 0), 0)
        tl.store(DW + ((OUT + q) * H + kh) * IG + head, diff)


@triton.jit
def _grads(Q, K, W, I, Dot, DS, DQ, DK, start, H: tl.constexpr, IG: tl.constexpr,
           KL: tl.constexpr, SLOTS: tl.constexpr, D: tl.constexpr,
           VIEWS: tl.constexpr, OUT: tl.constexpr, WORK: tl.constexpr, BD: tl.constexpr):
    row, head, j = tl.program_id(0), tl.program_id(1), tl.program_id(2)
    q, kh = row // H + start, row % H
    h = kh * IG + head
    (qo, qs), (ko, ks), (wo, ws), (io, ids) = VIEWS
    qout, kout = OUT
    index = tl.load(I + io + q * ids[0] + kh * ids[1] + j * ids[2]).to(tl.int64)
    if (index >= 0) & (index < KL):
        dot = tl.load(Dot + (row * IG + head) * SLOTS + j)
        delta = tl.load(DS + row * SLOTS + j)
        w = tl.load(W + wo + q * ws[0] + h * ws[1]).to(WORK)
        diff = delta * w * (dot > 0)
        d = tl.arange(0, BD)
        a = tl.load(Q + qo + q * qs[0] + h * qs[1] + d * qs[2], d < D, 0).to(WORK)
        b = tl.load(K + ko + index * ks[0] + kh * ks[1] + d * ks[2], d < D, 0).to(WORK)
        tl.atomic_add(DQ + ((qout + q) * H * IG + h) * D + d, diff * b, d < D, sem='relaxed')
        tl.atomic_add(DK + ((kout + index) * H + kh) * D + d, diff * a, d < D, sem='relaxed')


@triton.jit
def _sum_loss(Rows, Loss, N: tl.constexpr, BLOCK: tl.constexpr):
    i = tl.arange(0, BLOCK)
    loss = tl.sum(tl.load(Rows + i, i < N, 0), 0)
    tl.store(Loss, tl.load(Loss) + loss)


@triton.jit
def _ordered_grads(Q, K, W, I, Dot, DS, DQ, DK, start, H: tl.constexpr,
                   IG: tl.constexpr, T: tl.constexpr, KL: tl.constexpr,
                   SLOTS: tl.constexpr, D: tl.constexpr, VIEWS: tl.constexpr,
                   OUT: tl.constexpr, WORK: tl.constexpr):
    # One program owns each (KV head, feature block) across the query chunk.
    # Serial slot traversal retains duplicates and fixes the key gradient order.
    kh = tl.program_id(0)
    d = tl.program_id(1) * 32 + tl.arange(0, 32)
    (qo, qs), (ko, ks), (wo, ws), (io, ids) = VIEWS
    qout, kout = OUT
    for i in range(T):
        q = start + i
        row = i * H + kh
        for head in range(IG):
            h = kh * IG + head
            a = tl.load(Q + qo + q * qs[0] + h * qs[1] + d * qs[2], d < D, 0).to(WORK)
            w = tl.load(W + wo + q * ws[0] + h * ws[1]).to(WORK)
            accum = tl.full((32,), 0, WORK)
            for j in range(SLOTS):
                index = tl.load(I + io + q * ids[0] + kh * ids[1] + j * ids[2]).to(tl.int64)
                if (index >= 0) & (index < KL):
                    dot = tl.load(Dot + (row * IG + head) * SLOTS + j)
                    diff = tl.load(DS + row * SLOTS + j) * w * (dot > 0)
                    b = tl.load(K + ko + index * ks[0] + kh * ks[1] + d * ks[2], d < D, 0).to(WORK)
                    accum += diff * b
                    dest = DK + ((kout + index) * H + kh) * D + d
                    prior = tl.load(dest, d < D, 0)
                    tl.store(dest, prior + diff * a, d < D)
            tl.store(DQ + ((qout + q) * H * IG + h) * D + d, accum, d < D)


def sparse_lightning_indexer_grad_kl_loss_enhance(
    query, key, query_index, key_index, weights, topk_index, softmax_max=None,
    softmax_sum=None, query_rope=None, key_rope=None, scale_value=1.0, layout='TND',
    actual_seq_lengths_query=None, actual_seq_lengths_key=None, sparse_mode=3,
    deterministic=True, sparse_block_size=1,
):
    if layout not in ('TND', 'BSND') or sparse_mode not in (0, 3):
        raise ValueError('supported layouts are TND/BSND and sparse modes 0/3')
    if sparse_block_size != 1:
        raise ValueError('only token sparse indices are supported')
    packed = layout == 'TND'
    qt, kt = query.shape[-3], key.shape[-3]
    batches = 1 if packed else query.shape[0]
    q_lens = sequence_lengths(actual_seq_lengths_query, qt, batches, packed, allow_zero=True)
    k_lens = sequence_lengths(actual_seq_lengths_key, kt, batches, packed, allow_zero=True)
    if len(q_lens) != len(k_lens):
        raise ValueError('query and key must describe the same number of sequences')
    h, qh, ih = key.shape[-2], query.shape[-2], query_index.shape[-2]
    if qh % h or ih % h or weights.shape[-1] != ih:
        raise ValueError('query and indexer heads must be divisible by KV heads')
    qg, ig = qh // h, ih // h
    fp64 = query.dtype == torch.float64
    dtype, work = (torch.float64, tl.float64) if fp64 else (torch.float32, tl.float32)
    originals = (query_index, key_index, weights)
    dq, dk, dw = (zero_buffer(x, x.shape, dtype) for x in originals)
    loss = zero_buffer(query, (1,), dtype)
    d, di = query.shape[-1], query_index.shape[-1]
    slots = topk_index.shape[-1]
    qo = ko = 0
    for b, (ql, kl) in enumerate(zip(q_lens, k_lens)):
        if ql and kl and slots:
            qv, kv, iv, jv, wv, tv = (
                sequence_view(x, packed, b, off, rank)
                for x, off, rank in ((query, qo, 3), (key, ko, 3), (query_index, qo, 3),
                                     (key_index, ko, 3), (weights, qo, 2), (topk_index, qo, 3)))
            qout, kout = (qo, ko) if packed else (b * qt, b * kt)
            for start in range(0, ql, 16):
                tokens = min(16, ql - start)
                rows = tokens * h
                p = torch.empty((rows, qg, slots), dtype=dtype, device=query.device)
                dot = torch.empty((rows, ig, slots), dtype=dtype, device=query.device)
                ds = torch.empty((rows, slots), dtype=dtype, device=query.device)
                bs = triton.next_power_of_2(slots)
                loss_rows = torch.empty((rows,), dtype=dtype, device=query.device)
                _dots[(rows, qg, slots)](query, key, topk_index, p, start, h, qg, slots,
                    ql, kl, d, (qv, kv, tv), True, sparse_mode == 3, scale_value, work,
                    triton.next_power_of_2(d), enable_fp_fusion=False)
                _target[(rows * qg,)](p, slots, bs)
                _dots[(rows, ig, slots)](query_index, key_index, topk_index, dot, start,
                    h, ig, slots, ql, kl, di, (iv, jv, tv), False, False, 1, work,
                    triton.next_power_of_2(di), enable_fp_fusion=False)
                _loss[(rows,)](p, dot, weights, topk_index, ds, dw, loss_rows, start,
                    h, qg, ig, kl, slots, (wv, tv), qout, work, bs, enable_fp_fusion=False)
                _sum_loss[(1,)](loss_rows, loss, rows, triton.next_power_of_2(rows))
                grad_args = (query_index, key_index, weights, topk_index, dot, ds, dq, dk,
                             start, h, ig)
                if deterministic:
                    _ordered_grads[(h, triton.cdiv(di, 32))](*grad_args, tokens, kl, slots, di,
                        (iv, jv, wv, tv), (qout, kout), work, enable_fp_fusion=False)
                else:
                    _grads[(rows, ig, slots)](*grad_args, kl, slots, di, (iv, jv, wv, tv),
                        (qout, kout), work, triton.next_power_of_2(di), enable_fp_fusion=False)
        qo += ql
        ko += kl
    grads = (dq, dk, dw) if fp64 else tuple(cast_buffer(y, x.dtype) for x, y in zip(originals, (dq, dk, dw)))
    return (*grads, loss)
