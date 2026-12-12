import torch
import triton

from ._r2_a_quant import quant_rows


def dequant_swiglu_quant(x, weight_scale=None, activation_scale=None,
                        quant_scale=None, activate_left=False):
    dequant = x.dtype == torch.int32
    if dequant:
        assert weight_scale is not None and activation_scale is not None
    elif x.dtype in (torch.float16, torch.bfloat16):
        assert weight_scale is None and activation_scale is None
    assert x.size(-1) % 2 == 0
    n = x.size(-1) // 2
    y = torch.empty((*x.shape[:-1], n), dtype=torch.int8, device=x.device)
    scale = torch.empty(x.shape[:-1], dtype=torch.float32, device=x.device)
    if scale.numel():
        quant_rows[(scale.numel(),)](
            x, x, x, weight_scale, activation_scale, quant_scale, y, y, scale,
            tuple(x.shape[:-1]), x.stride(), (), 0,
            weight_scale.stride(-1) if dequant else 0,
            activation_scale.stride(-1) if dequant else 0,
            quant_scale.stride(-1) if quant_scale is not None else 0,
            n, triton.next_power_of_2(n), 2, dequant, quant_scale is not None,
            activate_left, 0, enable_fp_fusion=False,
        )
    return y, scale
