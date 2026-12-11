import torch

from ._r2_a_matmul import broadcast_strides, matmul


def weight_quant_batch_matmul(x, weight, antiquantScale, antiquantOffset=None,
                              bias=None):
    m, k = x.shape
    n = weight.size(-1)
    shape = (m, n)
    y = torch.empty(shape, dtype=x.dtype, device=x.device)
    if y.numel():
        matmul[(y.numel(),)](
            x, weight, antiquantScale, antiquantOffset, None, bias, y, None,
            (), x.stride(), weight.stride(), broadcast_strides(antiquantScale, shape),
            broadcast_strides(antiquantOffset, shape) if antiquantOffset is not None else (),
            (), broadcast_strides(bias, shape) if bias is not None else (),
            (), (), m, n, k, 32, 3, antiquantOffset is not None, False,
            2 if bias is not None else 0, 0, 0, 0, enable_fp_fusion=False,
        )
    return y
