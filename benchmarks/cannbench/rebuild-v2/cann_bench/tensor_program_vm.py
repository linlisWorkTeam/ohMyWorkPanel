import torch
import triton
import triton.language as tl

from ._r2_a_quant import cast_float


@triton.jit
def _mod(value, divisor: tl.constexpr):
    return (value % divisor + divisor) % divisor


@triton.jit
def _vm(P, X, TMP, Y, PS: tl.constexpr, XS: tl.constexpr,
        COUNT: tl.constexpr, R: tl.constexpr, W: tl.constexpr, B: tl.constexpr):
    j = tl.arange(0, B)
    dtype: tl.constexpr = TMP.dtype.element_ty
    for r in range(R):
        v = tl.load(X + r * XS[0] + j * XS[1], j < W, 0)
        tl.store(TMP + r * W + j, v.to(dtype), j < W)
    tl.debug_barrier()
    for t in range(COUNT):
        op = _mod(tl.load(P + t * PS[0]), 8)
        dst = _mod(tl.load(P + t * PS[0] + PS[1]), R)
        a = _mod(tl.load(P + t * PS[0] + 2 * PS[1]), R)
        b = _mod(tl.load(P + t * PS[0] + 3 * PS[1]), R)
        left = tl.load(TMP + a * W + j, j < W, 0)
        right = tl.load(TMP + b * W + j, j < W, 0)
        result = left
        if op == 0 or op == 1 or op == 6:
            if op == 0:
                result = left + right
            else:
                result = left * right
                if op == 6:
                    result = tl.load(TMP + dst * W + j, j < W, 0) + result
            result = tl.clamp(result, -10000.0, 10000.0, propagate_nan=tl.PropagateNan.ALL)
        elif op == 2:
            result = tl.maximum(left, 0.0, propagate_nan=tl.PropagateNan.ALL)
        elif op == 3:
            result = tl.full((B,), 1, dtype) * (tl.sum(left, 0) / W)
        elif op == 4:
            result = tl.maximum(left, right, propagate_nan=tl.PropagateNan.ALL)
        elif op == 5:
            result = tl.load(TMP + a * W + (j + W - 1) % W, j < W, 0)
        tl.debug_barrier()
        tl.store(TMP + dst * W + j, result, j < W)
        tl.debug_barrier()
    for r in range(R):
        v = tl.load(TMP + r * W + j, j < W, 0)
        tl.store(Y + r * W + j, cast_float(v, Y.dtype.element_ty), j < W)


def tensor_program_vm(program, init_regs):
    r, w = init_regs.shape
    y = torch.empty(init_regs.shape, dtype=init_regs.dtype, device=init_regs.device)
    if y.numel():
        dtype = torch.float64 if init_regs.dtype == torch.float64 else torch.float32
        scratch = torch.empty(init_regs.shape, dtype=dtype, device=init_regs.device)
        _vm[(1,)](program, init_regs, scratch, y, program.stride(), init_regs.stride(),
                  program.size(0), r, w, triton.next_power_of_2(w),
                  enable_fp_fusion=False)
    return y
