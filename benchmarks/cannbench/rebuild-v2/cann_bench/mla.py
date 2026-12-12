from ._r2_b_attention import attention


def mla(q_nope, q_rope, k_nope, k_rope, v, numKVHeads=1, scaleValue=-1.0,
        inputLayout='BSND', is_causal=False):
    return attention(q_nope, k_nope, v, scaleValue, is_causal, inputLayout,
                     query_rope=q_rope, key_rope=k_rope, kv_heads=numKVHeads)
