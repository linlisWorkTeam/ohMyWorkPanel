import torch

from ._r2_a_matmul import matmul


def q4_0_dequant_matmul(x, qweight, scales, out_features, in_features,
                        block_size=32, quant_type="q4_0"):
    if quant_type != "q4_0" or block_size != 32 or in_features % 32:
        raise ValueError("expected GGUF q4_0 with complete 32-element blocks")
    if x.size(-1) != in_features or qweight.numel() != out_features * in_features // 2:
        raise ValueError("inconsistent Q4 dimensions")
    if tuple(scales.shape) != (out_features, in_features // 32):
        raise ValueError("invalid Q4 scale shape")
    y = torch.empty((*x.shape[:-1], out_features), dtype=x.dtype, device=x.device)
    if y.numel():
        matmul[(y.numel(),)](
            x, qweight, scales, None, None, None, y, None,
            tuple(x.shape[:-1]), (*x.stride()[:-1], 0, x.stride(-1)), (0,) * x.ndim,
            scales.stride(), (), (), (), tuple(qweight.shape), qweight.stride(), 1, out_features,
            in_features, 32, 1, False, False, 0, 0, 0, 0,
            enable_fp_fusion=False,
        )
    return y
