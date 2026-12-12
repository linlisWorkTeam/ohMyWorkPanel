import torch
import triton
import triton.language as tl


@triton.jit
def _permutation(C, I, TOTAL, VALID, N: tl.constexpr, E: tl.constexpr, A: tl.constexpr,
                 CS: tl.constexpr, B: tl.constexpr):
    rank, expert = tl.program_id(0), tl.program_id(1)
    q = tl.arange(0, B)
    r, e = q // E, q % E
    c = tl.load(C + r * CS[0] + e * CS[1], q < N * E, 0).to(tl.int64)
    count = tl.load(C + rank * CS[0] + expert * CS[1])
    src = tl.sum(tl.where(q < rank * E + expert, c, 0), 0)
    dst = tl.sum(tl.where(e * N + r < expert * N + rank, c, 0), 0)
    valid = (tl.sum(c, 0) == A) & (tl.min(c, 0) >= 0)
    if rank == 0:
        tl.store(TOTAL + expert, tl.sum(tl.where(e == expert, c, 0), 0))
        if expert == 0:
            tl.store(VALID, valid)
    start = 0
    while valid & (start < count):
        i = start + tl.arange(0, 64)
        tl.store(I + dst + i, src + i, (i < count) & (dst + i >= 0) & (dst + i < A))
        start += 64


@triton.jit
def _gather(X, S, I, Y, Z, H: tl.constexpr, XS: tl.constexpr, SS: tl.constexpr,
            B: tl.constexpr, HAS_S: tl.constexpr):
    row = tl.program_id(0)
    source = tl.load(I + row)
    j = tl.arange(0, B)
    v = tl.load(X + source * XS[0] + j * XS[1], j < H, 0)
    tl.store(Y + row * H + j, v, j < H)
    scale = 0.0
    if HAS_S:
        scale = tl.load(S + source * SS)
    tl.store(Z + row, scale)


def moe_re_routing(tokens, expert_token_num_per_rank, per_token_scales=None,
                   expert_token_num_type=1, idx_type=0):
    if expert_token_num_type != 1 or idx_type != 0:
        raise ValueError("rerouting supports count output and gather indices")
    n, e = expert_token_num_per_rank.shape
    if n == 0 or e == 0:
        raise ValueError("rerouting requires at least one rank and expert")
    a, h = tokens.shape
    y = torch.empty(tokens.shape, device=tokens.device, dtype=tokens.dtype)
    z = torch.empty((a,), device=tokens.device, dtype=per_token_scales.dtype
                    if per_token_scales is not None else torch.float32)
    idx = torch.empty((a,), device=tokens.device, dtype=torch.int32)
    total = torch.empty((e,), device=tokens.device, dtype=expert_token_num_per_rank.dtype)
    valid = torch.empty((), device=tokens.device, dtype=torch.bool)
    _permutation[(n, e)](expert_token_num_per_rank, idx, total, valid, n, e, a,
                          expert_token_num_per_rank.stride(), triton.next_power_of_2(n * e))
    if not valid.item():
        raise AssertionError("nonnegative expert counts must sum to the number of tokens")
    if a:
        _gather[(a,)](tokens, per_token_scales, idx, y, z, h, tokens.stride(),
                       per_token_scales.stride(0) if per_token_scales is not None else 0,
                       triton.next_power_of_2(h), per_token_scales is not None)
    return y, z, idx, total
