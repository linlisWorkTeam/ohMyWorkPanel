"""CategoricalEmbeddingBag: lookup + sum/mean pooling over a [B,F,K] id bag."""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK = 256


@triton.jit
def _categorical_embedding_bag_kernel(
    idx_ptr,
    tab_ptr,
    bias_ptr,
    out_ptr,
    B,
    F,
    D,
    K: tl.constexpr,
    V,
    is0,
    is1,
    is2,
    ts0,
    ts1,
    bs0,
    bs1,
    PADDING_IDX,
    MEAN_POOL: tl.constexpr,
    HAS_BIAS: tl.constexpr,
    KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offs < B * F * D
    d = offs % D
    rest = offs // D
    f = rest % F
    b = rest // F

    acc = tl.zeros((BLOCK,), dtype=tl.float32)
    count = tl.zeros((BLOCK,), dtype=tl.int32)
    for k in range(0, K):
        raw = tl.load(
            idx_ptr + b * is0 + f * is1 + k * is2, mask=mask, other=0
        ).to(tl.int64)
        # padding_idx slots are excluded.  Ids outside [0, V) are outside the
        # public contract (golden raises); they are masked here to avoid an
        # out-of-bounds device read.
        valid = (raw != PADDING_IDX) & (raw >= 0) & (raw < V)
        safe = tl.where(valid, raw, 0).to(tl.int32)
        v = tl.load(tab_ptr + safe * ts0 + d * ts1, mask=mask, other=0.0).to(
            tl.float32
        )
        acc += tl.where(valid, v, 0.0)
        count += tl.where(valid, 1, 0)

    if MEAN_POOL:
        denom = tl.maximum(count, 1).to(tl.float32)
        acc = acc / denom

    if HAS_BIAS:
        bv = tl.load(bias_ptr + f * bs0 + d * bs1, mask=mask, other=0.0).to(
            tl.float32
        )
        acc += bv

    store_float(out_ptr, offs, acc, mask, KIND)


def categorical_embedding_bag(
    indices: torch.Tensor,
    embedding_table: torch.Tensor,
    bias: torch.Tensor = None,
    mean_pool: bool = False,
    padding_idx: int = -1,
) -> torch.Tensor:
    if indices.dim() != 3 or embedding_table.dim() != 2:
        raise ValueError("indices must be [B,F,K], embedding_table must be [V,D]")
    B, F, K = indices.shape
    V, D = embedding_table.shape
    if bias is not None and tuple(bias.shape) != (F, D):
        raise ValueError("bias must be [F,D]")

    out = torch.empty((B, F, D), dtype=embedding_table.dtype, device=embedding_table.device)
    n = B * F * D
    if n == 0:
        return out
    if bias is not None:
        bs0, bs1 = bias.stride()
    else:
        bs0 = bs1 = 0

    _categorical_embedding_bag_kernel[(triton.cdiv(n, _BLOCK),)](
        indices,
        embedding_table,
        bias if bias is not None else embedding_table,
        out,
        B,
        F,
        D,
        K,
        V,
        indices.stride(0),
        indices.stride(1),
        indices.stride(2),
        embedding_table.stride(0),
        embedding_table.stride(1),
        bs0,
        bs1,
        int(padding_idx),
        MEAN_POOL=bool(mean_pool),
        HAS_BIAS=bias is not None,
        KIND=float_kind(embedding_table.dtype),
        BLOCK=_BLOCK,
    )
    return out
