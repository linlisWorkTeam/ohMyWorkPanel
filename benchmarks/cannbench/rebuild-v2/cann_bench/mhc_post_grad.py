import math

import torch
import triton
import triton.language as tl

from ._r2_a_quant import cast_float, row_offset


@triton.jit
def _grad(DY, X, H, W, P, Y, SH: tl.constexpr, DS: tl.constexpr,
          XS: tl.constexpr, HS: tl.constexpr, WS: tl.constexpr, PS: tl.constexpr,
          COLS: tl.constexpr,
          ROWS: tl.constexpr, R: tl.constexpr, B: tl.constexpr, MODE: tl.constexpr):
    index = tl.program_id(0)
    token = index // (ROWS * COLS)
    i, j = index // COLS % ROWS, index % COLS
    db = row_offset(token, SH, DS)
    r = tl.arange(0, B)
    if MODE == 0:
        a = tl.load(H + row_offset(token, SH, HS) + i * HS[-2] + r * HS[-1], r < R, 0)
        b = tl.load(DY + db + r * DS[-2] + j * DS[-1], r < R, 0)
    elif MODE == 1:
        a = tl.load(X + row_offset(token, SH, XS) + i * XS[-2] + r * XS[-1], r < R, 0)
        b = tl.load(DY + db + j * DS[-2] + r * DS[-1], r < R, 0)
    elif MODE == 2:
        a = tl.load(P + row_offset(token, SH, PS) + r * PS[-1], r < R, 0)
        b = tl.load(DY + db + r * DS[-2] + j * DS[-1], r < R, 0)
    else:
        a = tl.load(W + row_offset(token, SH, WS) + r * WS[-1], r < R, 0)
        b = tl.load(DY + db + j * DS[-2] + r * DS[-1], r < R, 0)
    result = tl.sum(a.to(tl.float32) * b.to(tl.float32), 0)
    tl.store(Y + index, cast_float(result, Y.dtype.element_ty))


def mhc_post_grad(grad_output, x, h_res, h_out, h_post):
    prefix = tuple(grad_output.shape[:-2])
    n, d = grad_output.shape[-2:]
    outputs = []
    for mode, (shape, dtype, rows, cols, reduction) in enumerate((
        ((*prefix, n, d), grad_output.dtype, n, d, n),
        ((*prefix, n, n), h_res.dtype, n, n, d),
        ((*prefix, d), grad_output.dtype, 1, d, n),
        ((*prefix, n), h_res.dtype, 1, n, d),
    )):
        y = torch.empty(shape, dtype=dtype, device=x.device)
        if y.numel():
            _grad[(math.prod(shape),)](
                grad_output, x, h_res, h_out, h_post, y, prefix, grad_output.stride(),
                x.stride(), h_res.stride(), h_out.stride(), h_post.stride(),
                cols, rows, reduction, triton.next_power_of_2(reduction), mode,
                enable_fp_fusion=False,
            )
        outputs.append(y)
    return tuple(outputs)
