import torch
import triton
import triton.language as tl


@triton.jit
def _attention(Q, K, V, QR, KR, I, O,
               qs: tl.constexpr, ks: tl.constexpr, vs: tl.constexpr,
               qrs: tl.constexpr, krs: tl.constexpr, ids: tl.constexpr,
               S: tl.constexpr, H: tl.constexpr, SK: tl.constexpr, GROUP: tl.constexpr,
               D: tl.constexpr, DV: tl.constexpr, R: tl.constexpr, COUNT: tl.constexpr,
               SCALE: tl.constexpr, CAUSAL: tl.constexpr, SPARSE: tl.constexpr,
               TRANSPOSED: tl.constexpr, WORK: tl.constexpr,
               BD: tl.constexpr, BV: tl.constexpr, BR: tl.constexpr):
    row = tl.program_id(0)
    b, s, h = row // (S * H), row // H % S, row % H
    kh = h // GROUP
    d = tl.arange(0, BD)
    e = tl.arange(0, BV)
    q = tl.load(Q + b * qs[0] + s * qs[1] + h * qs[2] + d * qs[3], d < D, 0).to(WORK)
    if R:
        r = tl.arange(0, BR)
        qr = tl.load(QR + b * qrs[0] + s * qrs[1] + h * qrs[2] + r * qrs[3],
                     r < R, 0).to(WORK)
    maximum = tl.full((), -float('inf'), WORK)
    denominator = tl.full((), 0, WORK)
    accum = tl.full((BV,), 0, WORK)
    for start in range(tl.cdiv(COUNT, 16)):
        j = start * 16 + tl.arange(0, 16)
        if SPARSE:
            kpos = tl.load(I + b * ids[0] + s * ids[1] + kh * ids[2] + j * ids[3],
                           j < COUNT, -1)
        else:
            kpos = j
        valid = (j < COUNT) & (kpos >= 0) & (kpos < SK)
        take = valid & (kpos <= s + SK - S) if CAUSAL else valid
        k = tl.load(K + b * ks[0] + kpos[:, None] * ks[1] + kh * ks[2] + d[None, :] * ks[3],
                    valid[:, None] & (d[None, :] < D), 0).to(WORK)
        score = tl.sum(k * q[None, :], 1)
        if R:
            kr = tl.load(KR + b * krs[0] + kpos[:, None] * krs[1] + kh * krs[2] + r[None, :] * krs[3],
                         valid[:, None] & (r[None, :] < R), 0).to(WORK)
            score += tl.sum(kr * qr[None, :], 1)
        score = tl.where(take, score * SCALE, -float('inf'))
        new_max = tl.maximum(maximum, tl.max(score, 0))
        center = tl.where(new_max == -float('inf'), 0, new_max)
        carry = tl.exp(maximum - center)
        p = tl.exp(score - center)
        value = tl.load(V + b * vs[0] + kpos[:, None] * vs[1] + kh * vs[2] + e[None, :] * vs[3],
                        valid[:, None] & (e[None, :] < DV), 0).to(WORK)
        accum = accum * carry + tl.sum(p[:, None] * value, 0)
        denominator = denominator * carry + tl.sum(p, 0)
        maximum = new_max
    if SPARSE:
        denominator = tl.where(maximum == -float('inf'), 1, denominator)
    out_row = (b * H + h) * S + s if TRANSPOSED else row
    tl.store(O + out_row * DV + e, accum / denominator, e < DV)


def layout_metadata(tensor, transposed):
    order = (0, 2, 1, 3) if transposed else (0, 1, 2, 3)
    return tuple(tensor.shape[i] for i in order), tuple(tensor.stride(i) for i in order)


def attention(query, key, value, scale, causal, layout='BSND', query_rope=None,
              key_rope=None, indices=None, kv_heads=None):
    if layout not in ('BSND', 'BNSD'):
        raise ValueError('inputLayout must be BSND or BNSD')
    transposed = layout == 'BNSD'
    (b, s, h, d), qs = layout_metadata(query, transposed)
    (_, sk, hk, _), ks = layout_metadata(key, transposed)
    (_, _, _, dv), vs = layout_metadata(value, transposed)
    if hk == 0 or h % hk or (kv_heads is not None and kv_heads != hk):
        raise ValueError('KV heads must match the shape and divide query heads')
    if causal and s > sk:
        raise ValueError('right-bottom causal attention requires S <= S_kv')
    rope = query_rope.shape[-1] if query_rope is not None else 0
    _, qrs = layout_metadata(query_rope if rope else query, transposed)
    _, krs = layout_metadata(key_rope if rope else key, transposed)
    sparse = indices is not None
    count = indices.shape[-1] if sparse else sk
    _, ids = layout_metadata(indices if sparse else key, transposed)
    work = tl.float64 if query.dtype == torch.float64 else tl.float32
    out = torch.empty((*query.shape[:-1], dv), dtype=query.dtype, device=query.device)
    if out.numel():
        _attention[(b * s * h,)](
            query, key, value, query_rope if rope else query, key_rope if rope else key,
            indices if sparse else key, out, qs, ks, vs, qrs, krs, ids, s, h, sk,
            h // hk, d, dv, rope, count, (d + rope) ** -0.5 if scale <= 0 else scale,
            causal, sparse, transposed, work, triton.next_power_of_2(d),
            triton.next_power_of_2(dv), triton.next_power_of_2(max(1, rope)),
            enable_fp_fusion=False)
    return out
