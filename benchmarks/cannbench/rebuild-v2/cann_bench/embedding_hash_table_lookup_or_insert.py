"""EmbeddingHashTableLookupOrInsert (direct-mapped table, first-insert-wins).

Table state is an explicit input and is not mutated, matching the golden.  A
first Triton pass records, per empty slot, the smallest flattened query index
that misses it (atomic min); a second Triton pass materialises the looked-up /
inserted / filtered rows and per-query flags.
"""

import torch
import triton
import triton.language as tl

_BLOCK = 256


@triton.jit
def _winner_init_kernel(w_ptr, B, N, BLOCK: tl.constexpr):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    tl.store(w_ptr + offs, N, mask=offs < B)


@triton.jit
def _winner_pass_kernel(
    keys_ptr,
    tk_ptr,
    w_ptr,
    N,
    B,
    FILTER_FLAG: tl.constexpr,
    FILTER_KEY,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < N
    k = tl.load(keys_ptr + offs, mask=mask, other=0).to(tl.int64)
    active = mask
    if FILTER_FLAG:
        active = active & (k != FILTER_KEY)
    slot = (k % B).to(tl.int32)
    occupied = tl.load(tk_ptr + slot, mask=active, other=-1) >= 0
    miss = active & (~occupied)
    tl.atomic_min(w_ptr + slot, offs, mask=miss)


@triton.jit
def _init_vector(key, j, MASK: tl.constexpr, KNUTH: tl.constexpr, GOLD: tl.constexpr):
    s = (key * KNUTH) & MASK
    jj = (j * GOLD) & MASK
    h = s ^ jj
    return (h & 0x7FF).to(tl.float32) * 0.0009765625 - 1.0


@triton.jit
def _values_kernel(
    keys_ptr,
    tk_ptr,
    tv_ptr,
    w_ptr,
    val_ptr,
    flag_ptr,
    N,
    D,
    B,
    tv0,
    tv1,
    FILTER_FLAG: tl.constexpr,
    FILTER_KEY,
    MASK: tl.constexpr,
    KNUTH: tl.constexpr,
    GOLD: tl.constexpr,
    BLOCK: tl.constexpr,
):
    i = tl.program_id(0)
    pid = tl.program_id(1)
    d = pid * BLOCK + tl.arange(0, BLOCK)
    mask = d < D

    k = tl.load(keys_ptr + i).to(tl.int64)
    slot = (k % B).to(tl.int32)
    occupied = tl.load(tk_ptr + slot) >= 0
    w = tl.load(w_ptr + slot)
    wsafe = tl.minimum(w, N - 1).to(tl.int64)
    kw = tl.load(keys_ptr + wsafe).to(tl.int64)

    v_hit = tl.load(tv_ptr + slot * tv0 + d * tv1, mask=mask, other=0.0)
    v_win = _init_vector(k, d.to(tl.int64), MASK, KNUTH, GOLD)
    v_other = _init_vector(kw, d.to(tl.int64), MASK, KNUTH, GOLD)
    v = tl.where(occupied, v_hit, tl.where(w == i, v_win, v_other))
    flag = tl.where(occupied, 2, tl.where(w == i, 1, 2))

    if FILTER_FLAG:
        filt = k == FILTER_KEY
        v = tl.where(filt, 0.0, v)
        flag = tl.where(filt, 0, flag)

    tl.store(val_ptr + i * D + d, v, mask=mask)
    if pid == 0:
        tl.store(flag_ptr + i, flag)


def embedding_hash_table_lookup_or_insert(
    table_keys: torch.Tensor,
    table_values: torch.Tensor,
    keys: torch.Tensor,
    bucket_size: int,
    embedding_dim: int,
    filter_key_flag: bool = False,
    filter_key: int = -1,
):
    if table_keys.dim() != 1:
        raise ValueError("table_keys must be [bucket_size]")
    if table_values.dim() != 2:
        raise ValueError("table_values must be [bucket_size, embedding_dim]")
    b = int(bucket_size)
    d = int(embedding_dim)
    if table_keys.numel() != b:
        raise ValueError("bucket_size must equal table_keys.numel()")
    if tuple(table_values.shape) != (b, d):
        raise ValueError("table_values shape must be [bucket_size, embedding_dim]")
    if not keys.is_contiguous():
        raise ValueError("keys must be contiguous for this basic implementation")
    kq = keys.reshape(-1)
    n = kq.numel()

    values = torch.empty((n, d), dtype=torch.float32, device=table_values.device)
    flags = torch.empty((n,), dtype=torch.int32, device=table_values.device)
    if n == 0:
        return values, flags

    winner = torch.empty((b,), dtype=torch.int32, device=table_values.device)
    _winner_init_kernel[(triton.cdiv(b, _BLOCK),)](winner, b, n, BLOCK=_BLOCK)
    _winner_pass_kernel[(triton.cdiv(n, _BLOCK),)](
        kq,
        table_keys,
        winner,
        n,
        b,
        FILTER_FLAG=bool(filter_key_flag),
        FILTER_KEY=int(filter_key),
        BLOCK=_BLOCK,
    )

    tv0, tv1 = table_values.stride()
    _values_kernel[(n, triton.cdiv(d, _BLOCK))](
        kq,
        table_keys,
        table_values,
        winner,
        values,
        flags,
        n,
        d,
        b,
        tv0,
        tv1,
        FILTER_FLAG=bool(filter_key_flag),
        FILTER_KEY=int(filter_key),
        MASK=0xFFFFFFFF,
        KNUTH=2654435761,
        GOLD=2654435769,
        BLOCK=_BLOCK,
    )
    return values, flags
