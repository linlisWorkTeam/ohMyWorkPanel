import torch
import triton
import triton.language as tl

from ._r2_b_matrix import matmul, row_transform, spec


@triton.jit
def _rope(X, Cos, Sin, Out, S: tl.constexpr, H: tl.constexpr, R: tl.constexpr,
          WIDTH: tl.constexpr, OFFSET: tl.constexpr, cs: tl.constexpr,
          ss: tl.constexpr, CB: tl.constexpr, CT: tl.constexpr,
          SB: tl.constexpr, ST: tl.constexpr, BR: tl.constexpr):
    row = tl.program_id(0)
    b, s = row // (S * H), row // H % S
    d = tl.arange(0, BR)
    partner = (d + R // 2) % R
    x = tl.load(X + row * WIDTH + OFFSET + d, d < R, 0).to(tl.float32)
    r = tl.load(X + row * WIDTH + OFFSET + partner, d < R, 0).to(tl.float32)
    c = tl.load(Cos + b * CB * cs[0] + s * CT * cs[1] + d * cs[2], d < R, 0).to(tl.float32)
    sn = tl.load(Sin + b * SB * ss[0] + s * ST * ss[1] + d * ss[2], d < R, 0).to(tl.float32)
    tl.store(Out + row * R + d, x * c + tl.where(d < R // 2, -r, r) * sn, d < R)


def mla_prolog(token_x, w_dq, w_uq_qr, w_uk, w_dkv_kr, rmsnorm_gamma_cq,
               rmsnorm_gamma_ckv, rope_sin, rope_cos, n_heads,
               rmsnorm_epsilon_cq=1e-5, rmsnorm_epsilon_ckv=1e-5):
    b, s, e = token_x.shape
    h, d, c = w_uk.shape
    r = rope_sin.shape[-1]
    if h != n_heads or r % 2:
        raise ValueError('invalid head count or rotary width')
    dtype = token_x.dtype
    work = torch.float64 if dtype == torch.float64 else torch.float32
    xs = token_x.stride()
    ts = spec(token_x, (b, 1, s, e), (xs[0], 0, xs[1], xs[2]))

    def weight(w):
        return spec(w, (1, 1, *w.shape), (0, 0, *w.stride()))

    def alloc_rope(base, heads, width, offset, shape):
        out = torch.empty(shape, dtype=dtype, device=token_x.device)
        if out.numel():
            _rope[(b * s * heads,)](base, rope_cos, rope_sin, out, s, heads, r, width, offset,
                rope_cos.stride(), rope_sin.stride(), rope_cos.shape[0] != 1,
                rope_cos.shape[1] != 1, rope_sin.shape[0] != 1, rope_sin.shape[1] != 1,
                triton.next_power_of_2(r), enable_fp_fusion=False)
        return out

    cq = row_transform(matmul(ts, weight(w_dq), work), work, 1,
                       rmsnorm_epsilon_cq, rmsnorm_gamma_cq, torch.float32)
    qr, _, _, _ = matmul(cq, weight(w_uq_qr), work)
    # Batch axis of this virtual matrix is the flattened token axis.
    qc = spec(qr, (b * s, h, 1, d), (h * (d + r), d + r, 0, 1))
    uk = spec(w_uk, (1, h, d, c), (0, *w_uk.stride()))
    projected, _, _, _ = matmul(qc, uk, work)
    query = torch.empty((b, s, h, c), dtype=dtype, device=token_x.device)
    if query.numel():
        _copy_projection[(triton.cdiv(query.numel(), 256),)](projected, query, query.numel())
    query_rope = alloc_rope(qr, h, d + r, d, (b, s, h, r))
    kv, _, _, _ = matmul(ts, weight(w_dkv_kr), work)
    kv_view = spec(kv, (b, 1, s, c), (s * (c + r), 0, c + r, 1))
    ckv = torch.empty((b, s, c), dtype=dtype, device=token_x.device)
    norm, _, _, _ = row_transform(kv_view, dtype, 1, rmsnorm_epsilon_ckv,
                                   rmsnorm_gamma_ckv, torch.float32)
    if ckv.numel():
        _copy_projection[(triton.cdiv(ckv.numel(), 256),)](norm, ckv, ckv.numel())
    key_rope = alloc_rope(kv, 1, c + r, c, (b, s, r))
    return query, query_rope, ckv, key_rope


@triton.jit
def _copy_projection(X, Y, N: tl.constexpr):
    i = tl.program_id(0) * 256 + tl.arange(0, 256)
    tl.store(Y + i, tl.load(X + i, i < N, 0), i < N)
