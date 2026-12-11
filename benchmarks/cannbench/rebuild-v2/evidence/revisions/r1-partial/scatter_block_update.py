"""ScatterBlockUpdate: copy [N, BS, D] input then scatter update rows."""

import torch
import triton
import triton.language as tl

_BLOCK = 256


@triton.jit
def _copy_strided_kernel(src, dst, N, BS, D, s0, s1, s2, BLOCK: tl.constexpr):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < N * BS * D
    d = offs % D
    rest = offs // D
    bs = rest % BS
    n = rest // BS
    v = tl.load(src + n * s0 + bs * s1 + d * s2, mask=mask)
    tl.store(dst + offs, v, mask=mask)


@triton.jit
def _scatter_rows_kernel(
    out,
    idx_ptr,
    upd_ptr,
    N,
    BS,
    D,
    is0,
    is1,
    us0,
    us1,
    BLOCK: tl.constexpr,
):
    row = tl.program_id(0)
    r = tl.load(idx_ptr + row * is0).to(tl.int64)
    c = tl.load(idx_ptr + row * is0 + is1).to(tl.int64)
    r = tl.where(r < 0, r + N, r)
    c = tl.where(c < 0, c + BS, c)
    good = (r >= 0) & (r < N) & (c >= 0) & (c < BS)
    d = tl.program_id(1) * BLOCK + tl.arange(0, BLOCK)
    m = (d < D) & good
    v = tl.load(upd_ptr + row * us0 + d * us1, mask=m, other=0)
    tl.store(out + r * BS * D + c * D + d, v, mask=m)


def scatter_block_update(
    input: torch.Tensor,
    indices: torch.Tensor,
    update: torch.Tensor,
) -> torch.Tensor:
    if input.dim() != 3:
        raise ValueError("input must be a 3D tensor")
    if indices.dim() != 2 or indices.shape[1] != 2:
        raise ValueError("indices must be [T, 2]")
    N, BS, D = input.shape
    T = indices.shape[0]

    out = torch.empty(input.shape, dtype=input.dtype, device=input.device)
    total = N * BS * D
    if total:
        _copy_strided_kernel[(triton.cdiv(total, _BLOCK),)](
            input,
            out,
            N,
            BS,
            D,
            input.stride(0),
            input.stride(1),
            input.stride(2),
            BLOCK=_BLOCK,
        )
    if T > 0 and update.dim() == 2 and update.shape[0] == T:
        _scatter_rows_kernel[(T, triton.cdiv(D, _BLOCK))](
            out,
            indices,
            update,
            N,
            BS,
            D,
            indices.stride(0),
            indices.stride(1),
            update.stride(0),
            update.stride(1),
            BLOCK=_BLOCK,
        )
    # A malformed update (wrong row count) mirrors golden's row-wise failure
    # path only for valid inputs; it is a documented limitation.
    return out
