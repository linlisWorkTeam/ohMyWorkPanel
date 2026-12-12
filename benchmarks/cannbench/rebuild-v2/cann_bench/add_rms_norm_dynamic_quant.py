import torch
import triton

from ._r2_a_quant import quant_rows


def add_rms_norm_dynamic_quant(x1, x2, gamma, epsilon=1e-6):
    y = torch.empty(x1.shape, dtype=torch.int8, device=x1.device)
    added = torch.empty(x1.shape, dtype=x1.dtype, device=x1.device)
    scale = torch.empty(x1.shape[:-1], dtype=torch.float32, device=x1.device)
    n = x1.size(-1)
    if scale.numel():
        quant_rows[(scale.numel(),)](
            x1, x2, gamma, x1, x1, x1, y, added, scale, tuple(x1.shape[:-1]),
            x1.stride(), x2.stride(), gamma.stride(-1), 0, 0, 0, n,
            triton.next_power_of_2(n), 1, False, False, False, epsilon,
            enable_fp_fusion=False,
        )
    return y, added, scale
