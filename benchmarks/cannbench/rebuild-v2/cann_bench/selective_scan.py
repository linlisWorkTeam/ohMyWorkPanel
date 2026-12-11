import torch
import triton
import triton.language as tl


@triton.jit
def _scan(U, Delta, A, B, C, Skip, Z, Y, L: tl.constexpr, D: tl.constexpr,
          N: tl.constexpr, us: tl.constexpr, ds: tl.constexpr, a: tl.constexpr,
          bs: tl.constexpr, cs: tl.constexpr, ss: tl.constexpr, zs: tl.constexpr,
          BN: tl.constexpr):
    b, d = tl.program_id(0), tl.program_id(1)
    n = tl.arange(0, BN)
    rate = tl.load(A + d * a[0] + n * a[1], n < N, 0).to(tl.float32)
    skip = tl.load(Skip + d * ss).to(tl.float32)
    state = tl.full((BN,), 0, tl.float32)
    for t in range(L):
        u = tl.load(U + b * us[0] + t * us[1] + d * us[2]).to(tl.float32)
        delta = tl.load(Delta + b * ds[0] + t * ds[1] + d * ds[2]).to(tl.float32)
        proj_in = tl.load(B + b * bs[0] + t * bs[1] + n * bs[2], n < N, 0).to(tl.float32)
        proj_out = tl.load(C + b * cs[0] + t * cs[1] + n * cs[2], n < N, 0).to(tl.float32)
        z = tl.load(Z + b * zs[0] + t * zs[1] + d * zs[2]).to(tl.float32)
        state = tl.exp(delta * rate) * state + (delta * u) * proj_in
        result = tl.sum(tl.where(n < N, state * proj_out, 0), 0) + skip * u
        tl.store(Y + (b * L + t) * D + d, result * (z / (1 + tl.exp(-z))))


def selective_scan(u, delta, A, B_mat, C_mat, D_skip, z):
    b, length, d = u.shape
    n = A.shape[1]
    out = torch.empty(u.shape, dtype=u.dtype, device=u.device)
    if out.numel():
        _scan[(b, d)](u, delta, A, B_mat, C_mat, D_skip, z, out, length, d, n,
                      u.stride(), delta.stride(), A.stride(), B_mat.stride(),
                      C_mat.stride(), D_skip.stride(0), z.stride(),
                      triton.next_power_of_2(n), enable_fp_fusion=False)
    return out
