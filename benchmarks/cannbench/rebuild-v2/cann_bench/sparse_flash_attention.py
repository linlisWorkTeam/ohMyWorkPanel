import math

import torch

from ._r2_b_attention import attention, layout_metadata
from ._r2_b_validation import validate_values


def sparse_flash_attention(query, key, value, sparseIndices, scaleValue,
                           inputLayout='BSND', is_causal=False):
    if inputLayout not in ('BSND', 'BNSD'):
        raise ValueError('inputLayout must be BSND or BNSD')
    if any(x.ndim != 4 for x in (query, key, value, sparseIndices)):
        raise ValueError('all inputs must have rank four')
    q, k, v, i = (layout_metadata(x, inputLayout == 'BNSD')[0]
                  for x in (query, key, value, sparseIndices))
    b, s, h, d = q
    bk, sk, hk, dk = k
    dv = v[-1]
    if min(*q, *k, *v) <= 0 or b > 64 or s > 2048 or sk > 16384 or h > 256 or hk > 64:
        raise ValueError('shape outside supported range')
    if bk != b or dk != d or v[:3] != k[:3] or dv > d or d % 64 or dv % 64:
        raise ValueError('incompatible query, key and value shapes')
    if i[:3] != (b, s, hk) or not 1 <= i[-1] <= min(2048, sk):
        raise ValueError('incompatible sparse index shape')
    if not math.isfinite(scaleValue) or scaleValue <= 0:
        raise ValueError('scaleValue must be positive and finite')
    if query.dtype != key.dtype or query.dtype != value.dtype:
        raise ValueError('query, key and value dtypes must match')
    if sparseIndices.dtype not in (torch.int32, torch.int64):
        raise ValueError('sparseIndices must be integer')
    validate_values(sparseIndices, 'sparseIndices entries must lie in [0,S2)', sk)
    return attention(query, key, value, scaleValue, is_causal, inputLayout,
                     indices=sparseIndices)
