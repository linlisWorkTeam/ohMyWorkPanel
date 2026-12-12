from ._r2_b_attention import attention


def gqa(query, key, value, scaleValue=-1.0, is_causal=False):
    return attention(query, key, value, scaleValue, is_causal)
