import torch

from ._r2_a_matmul import broadcast_strides, matmul


def quant_matmul(x1, x2, scale, offset=None, pertoken_scale=None, bias=None,
                  output_dtype=None):
    if output_dtype not in (None, "float16", "bfloat16"):
        raise ValueError(f"unsupported output_dtype: {output_dtype}")
    batch = tuple(torch.broadcast_shapes(x1.shape[:-2], x2.shape[:-2]))
    m, k = x1.shape[-2:]
    n = x2.size(-1)
    shape = (*batch, m, n)
    y = torch.empty(shape, dtype=torch.bfloat16 if output_dtype == "bfloat16"
                    else torch.float16, device=x1.device)
    ps = ()
    if pertoken_scale is not None:
        ps = (*broadcast_strides(pertoken_scale, shape[:-1]), 0)
    if y.numel():
        matmul[(y.numel(),)](
            x1, x2, scale, offset, pertoken_scale, bias, y, None, batch,
            broadcast_strides(x1, shape), broadcast_strides(x2, shape),
            broadcast_strides(scale, shape),
            broadcast_strides(offset, shape) if offset is not None else (),
            ps, broadcast_strides(bias, shape) if bias is not None else (),
            (), (), m, n, k, 32, 2, offset is not None, pertoken_scale is not None,
            0 if bias is None else 1 if bias.dtype == torch.int32 else 2,
            0, 0, 0, enable_fp_fusion=False,
        )
    return y
