import triton
import triton.language as tl

from ._r2_b_validation import validate_values


@triton.jit
def _append(K, V, NewK, NewV, Slots, token, PAGE: tl.constexpr,
            H: tl.constexpr, D: tl.constexpr, ks: tl.constexpr, vs: tl.constexpr,
            nks: tl.constexpr, nvs: tl.constexpr, ss: tl.constexpr):
    i = tl.program_id(0) * 256 + tl.arange(0, 256)
    slot = tl.load(Slots + token * ss).to(tl.int64)
    block, page = slot // PAGE, slot % PAGE
    h, d = i // D, i % D
    nk = tl.load(NewK + token * nks[0] + h * nks[1] + d * nks[2], i < H * D, 0)
    nv = tl.load(NewV + token * nvs[0] + h * nvs[1] + d * nvs[2], i < H * D, 0)
    tl.store(K + block * ks[0] + page * ks[1] + h * ks[2] + d * ks[3], nk, i < H * D)
    tl.store(V + block * vs[0] + page * vs[1] + h * vs[2] + d * vs[3], nv, i < H * D)


def kv_cache_append(k_cache, v_cache, new_k, new_v, slot_mapping):
    if k_cache.ndim != 4 or v_cache.shape != k_cache.shape:
        raise ValueError('k_cache and v_cache must share a rank-four shape')
    if new_k.ndim != 3 or new_k.shape != new_v.shape or new_k.shape[1:] != k_cache.shape[2:]:
        raise ValueError('new_k and new_v must share shape [T,H,D] matching the cache')
    if slot_mapping.shape != (new_k.shape[0],):
        raise ValueError('slot_mapping must be [T]')
    for x in (k_cache, v_cache, new_k, new_v):
        validate_values(x, 'cache and new token tensors must contain finite values')
    blocks, page, heads, width = k_cache.shape
    validate_values(slot_mapping, 'slot_mapping is out of range', blocks * page)
    if heads and width:
        # Separate launches order writes to repeated slots on the current stream.
        for token in range(new_k.shape[0]):
            _append[(triton.cdiv(heads * width, 256),)](
                k_cache, v_cache, new_k, new_v, slot_mapping, token, page, heads, width,
                k_cache.stride(), v_cache.stride(), new_k.stride(), new_v.stride(),
                slot_mapping.stride(0))
    return k_cache, v_cache
