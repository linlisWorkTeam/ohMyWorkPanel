import torch
import triton
import triton.language as tl


@triton.jit
def _sinkhorn(X, Y, S: tl.constexpr, N: tl.constexpr, T: tl.constexpr,
              ITER: tl.constexpr, EPS: tl.constexpr):
    batch = tl.program_id(0)
    r = tl.arange(0, T)
    valid = (r[:, None] < N) & (r[None, :] < N)
    x = tl.load(X + batch * S[0] + r[:, None] * S[1] + r[None, :] * S[2],
                valid, -float("inf"))
    maximum = tl.max(tl.where(x == x, x, -float("inf")), 1)
    maximum = tl.where(tl.sum((x != x).to(tl.int32), 1) > 0, float("nan"), maximum)
    maximum = tl.where(r < N, maximum, 0)
    x = tl.where(valid, tl.exp(x - maximum[:, None]), 0)
    row_sum = tl.where(r < N, tl.sum(x, 1), 1)
    x = tl.where(valid, x / row_sum[:, None] + EPS, 0)
    x = tl.where(valid, x / (tl.sum(x, 0)[None, :] + EPS), 0)
    for _ in range(1, ITER):
        x = tl.where(valid, x / (tl.sum(x, 1)[:, None] + EPS), 0)
        x = tl.where(valid, x / (tl.sum(x, 0)[None, :] + EPS), 0)
    tl.store(Y + batch * N * N + r[:, None] * N + r[None, :], x, valid)


def mhc_sinkhorn(comb, iter_step=20, eps=1e-6):
    batch, n, cols = comb.shape
    assert n == cols
    y = torch.empty(comb.shape, dtype=comb.dtype, device=comb.device)
    if y.numel():
        _sinkhorn[(batch,)](comb, y, comb.stride(), n, triton.next_power_of_2(n),
                             iter_step, eps)
    return y
