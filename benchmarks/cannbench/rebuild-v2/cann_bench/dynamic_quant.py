import math

import torch
import triton

from ._r2_a_quant import quant_rows


def dynamic_quant(x: torch.Tensor) -> tuple[torch.Tensor, torch.Tensor]:
    y = torch.empty(x.shape, dtype=torch.int8, device=x.device)
    scale = torch.empty(x.shape[:-1], dtype=torch.float32, device=x.device)
    n = x.size(-1)
    if scale.numel():
        quant_rows[(math.prod(x.shape[:-1]),)](
            x, x, x, x, x, x, y, y, scale, tuple(x.shape[:-1]), x.stride(), (),
            0, 0, 0, 0, n, triton.next_power_of_2(n), 0, False, False, False, 0,
            enable_fp_fusion=False,
        )
    return y, scale
