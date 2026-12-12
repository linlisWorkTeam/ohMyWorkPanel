"""FftConv (Hyena causal global convolution), basic direct-time implementation.

The golden computes ``irfft(rfft(u, 2L) * rfft(k, 2L))[..., :L] + u * bias``.
With the 2L zero padding that is exactly the causal linear convolution
``y[t] = sum_{j=0..t} k[j] * u[t-j]`` plus the residual gate.  This candidate
evaluates that equivalent convolution directly in a Triton kernel; it is the
same numerical operation (fp32) but deliberately not an FFT, so the large
public shapes are expected to be much slower than an FFT implementation.
"""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, store_float

_BLOCK_T = 64


@triton.jit
def _fft_conv_kernel(
    u_ptr,
    k_ptr,
    b_ptr,
    y_ptr,
    D,
    L: tl.constexpr,
    us0,
    us1,
    us2,
    ks0,
    ks1,
    bs0,
    os0,
    os1,
    os2,
    KIND: tl.constexpr,
    BLOCK_T: tl.constexpr,
):
    bd = tl.program_id(0)
    tile = tl.program_id(1)
    b = bd // D
    d = bd % D
    t = tile * BLOCK_T + tl.arange(0, BLOCK_T)
    mask = t < L

    ub = u_ptr + b * us0 + d * us1
    acc = tl.zeros((BLOCK_T,), dtype=tl.float32)
    for j in range(0, L):
        kv = tl.load(k_ptr + d * ks0 + j * ks1).to(tl.float32)
        ok = mask & (t >= j)
        uv = tl.load(ub + (t - j) * us2, mask=ok, other=0.0).to(tl.float32)
        acc += kv * uv

    # Residual gate: u * bias[d].
    uv0 = tl.load(ub + t * us2, mask=mask, other=0.0).to(tl.float32)
    bv = tl.load(b_ptr + d * bs0).to(tl.float32)
    acc += uv0 * bv
    store_float(y_ptr, b * os0 + d * os1 + t * os2, acc, mask, KIND)


def fft_conv(
    u: torch.Tensor,
    k_filter: torch.Tensor,
    bias: torch.Tensor,
) -> torch.Tensor:
    if u.dim() != 3:
        raise ValueError("u must be [B,D,L]")
    if k_filter.dim() != 2:
        raise ValueError("k_filter must be [D,L]")
    if bias.dim() != 1:
        raise ValueError("bias must be [D]")
    B, D, L = u.shape
    if tuple(k_filter.shape) != (D, L):
        raise ValueError("k_filter shape must be [D,L]")
    if tuple(bias.shape) != (D,):
        raise ValueError("bias shape must be [D]")

    out = torch.empty((B, D, L), dtype=u.dtype, device=u.device)
    if B * D * L == 0:
        return out
    _fft_conv_kernel[(B * D, triton.cdiv(L, _BLOCK_T))](
        u,
        k_filter,
        bias,
        out,
        D,
        L=L,
        us0=u.stride(0),
        us1=u.stride(1),
        us2=u.stride(2),
        ks0=k_filter.stride(0),
        ks1=k_filter.stride(1),
        bs0=bias.stride(0),
        os0=out.stride(0),
        os1=out.stride(1),
        os2=out.stride(2),
        KIND=float_kind(u.dtype),
        BLOCK_T=_BLOCK_T,
    )
    return out
