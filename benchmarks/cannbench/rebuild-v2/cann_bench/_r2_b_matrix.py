import torch
import triton
import triton.language as tl


def spec(tensor, shape=None, strides=None, offset=0):
    return tensor, tuple(tensor.shape if shape is None else shape), (
        tensor.stride() if strides is None else tuple(strides)), offset


def transpose(view):
    x, shape, stride, offset = view
    return spec(x, (*shape[:-2], shape[-1], shape[-2]),
                (*stride[:-2], stride[-1], stride[-2]), offset)


@triton.jit
def _mat(A, B, O, M: tl.constexpr, N: tl.constexpr, K: tl.constexpr,
         H: tl.constexpr, sa: tl.constexpr, sb: tl.constexpr, oa: tl.constexpr,
         ob: tl.constexpr, WORK: tl.constexpr, R: tl.constexpr):
    i = tl.program_id(0)
    n, m, h, b = i % N, i // N % M, i // (N * M) % H, i // (N * M * H)
    k = tl.arange(0, R)
    a = tl.load(A + oa + b * sa[0] + h * sa[1] + m * sa[2] + k * sa[3], k < K, 0).to(WORK)
    v = tl.load(B + ob + b * sb[0] + h * sb[1] + k * sb[2] + n * sb[3], k < K, 0).to(WORK)
    tl.store(O + i, tl.sum(a * v, 0))


def matmul(a, b, dtype):
    x, (batch, heads, rows, width), xs, xo = a
    y, (_, _, _, cols), ys, yo = b
    out = torch.empty((batch, heads, rows, cols), device=x.device, dtype=dtype)
    if out.numel():
        _mat[(out.numel(),)](x, y, out, rows, cols, width, heads, xs, ys, xo, yo,
                             tl.float64 if dtype == torch.float64 else tl.float32,
                             triton.next_power_of_2(max(1, width)), enable_fp_fusion=False)
    return spec(out)


@triton.jit
def _row(X, G, O, H: tl.constexpr, M: tl.constexpr, D: tl.constexpr,
         sx: tl.constexpr, gs: tl.constexpr, off: tl.constexpr, EPS: tl.constexpr,
         MODE: tl.constexpr, WORK: tl.constexpr, R: tl.constexpr):
    i = tl.program_id(0)
    m, h, b = i % M, i // M % H, i // (M * H)
    d = tl.arange(0, R)
    x = tl.load(X + off + b * sx[0] + h * sx[1] + m * sx[2] + d * sx[3], d < D, 0).to(WORK)
    if MODE == 1:
        g = tl.load(G + d * gs, d < D, 0).to(WORK)
        result = g * x / tl.sqrt(tl.sum(x * x, 0) / D + EPS)
    elif MODE == 2:
        result = x / (tl.sqrt(tl.sum(x * x, 0)) + EPS)
    else:
        result = x
    tl.store(O + i * D + d, result, d < D)


def row_transform(view, dtype, mode=0, eps=1e-6, gamma=None, work_dtype=None):
    x, (b, h, m, d), strides, offset = view
    out = torch.empty((b, h, m, d), device=x.device, dtype=dtype)
    if out.numel():
        _row[(b * h * m,)](x, gamma if gamma is not None else x, out, h, m, d,
                             strides, gamma.stride(0) if gamma is not None else 0,
                             offset, eps, mode, tl.float64 if (work_dtype or dtype) == torch.float64 else tl.float32,
                             triton.next_power_of_2(d), enable_fp_fusion=False)
    return spec(out)
