import torch
import triton
import triton.language as tl

from ._r1_a_common import cvt_out, f32, kind_of, linear_to_offset, shape_strides

SUPPORTED = (torch.float16, torch.bfloat16, torch.float32)
_CHUNK = 2048


@triton.jit
def _rms_norm_kernel(
    x_ptr,
    g_ptr,
    y_ptr,
    d_len,
    row_dims,
    in_row_strides,
    out_row_strides,
    in_axis_stride,
    out_axis_stride,
    gamma_stride,
    eps,
    OUT_KIND: tl.constexpr,
    ND_ROW: tl.constexpr,
    NUM_BLOCKS: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    base = linear_to_offset(pid, row_dims, in_row_strides, ND_ROW)
    out_base = linear_to_offset(pid, row_dims, out_row_strides, ND_ROW)

    sumsq = tl.zeros((), dtype=tl.float32)
    for c in tl.static_range(NUM_BLOCKS):
        pos = c * BLOCK + tl.arange(0, BLOCK)
        valid = pos < d_len
        vals = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0.0).to(tl.float32)
        sumsq += tl.sum(tl.where(valid, vals * vals, 0.0), axis=0)

    mean = sumsq / d_len
    inv = 1.0 / tl.sqrt(mean + eps)
    for c in tl.static_range(NUM_BLOCKS):
        pos = c * BLOCK + tl.arange(0, BLOCK)
        valid = pos < d_len
        vals = tl.load(x_ptr + base + pos.to(tl.int64) * in_axis_stride, mask=valid, other=0.0).to(tl.float32)
        gamma = tl.load(g_ptr + pos.to(tl.int64) * gamma_stride, mask=valid, other=0.0).to(tl.float32)
        result = vals * inv * gamma
        out_off = out_base + pos.to(tl.int64) * out_axis_stride
        tl.store(y_ptr + out_off, cvt_out(result, OUT_KIND), mask=valid)


def rms_norm(x: torch.Tensor, gamma: torch.Tensor, epsilon: float = 1e-6) -> torch.Tensor:
    if not isinstance(x, torch.Tensor) or not isinstance(gamma, torch.Tensor):
        raise TypeError("x and gamma must be torch.Tensors")
    if x.dtype not in SUPPORTED:
        raise TypeError(f"unsupported x dtype {x.dtype}")
    if gamma.dtype != x.dtype:
        raise TypeError("gamma dtype must match x dtype")
    ndim = x.dim()
    if ndim == 0:
        raise ValueError("rms_norm requires rank >= 1")
    shape = tuple(x.shape)
    strides = tuple(x.stride())
    d_len = shape[-1]
    if gamma.numel() != d_len:
        raise ValueError("gamma numel must equal the last dimension")

    out = torch.empty(shape, dtype=x.dtype, device=x.device)
    rows = out.numel() // d_len if d_len else 0
    if rows == 0 or d_len == 0:
        return out

    row_dims = tuple(reversed(shape[:-1]))
    in_row_strides = tuple(reversed(strides[:-1]))
    out_s = shape_strides(shape)
    out_row_strides = tuple(reversed(out_s[:-1]))
    block = min(_CHUNK, 1 << max(0, (d_len - 1).bit_length()))
    num_blocks = (d_len + block - 1) // block
    gamma_stride = gamma.stride(0) if gamma.dim() > 0 else 0
    _rms_norm_kernel[(rows,)](
        x,
        gamma,
        out,
        d_len,
        row_dims,
        in_row_strides,
        out_row_strides,
        strides[-1],
        out_s[-1],
        gamma_stride,
        f32(epsilon),
        OUT_KIND=kind_of(x.dtype),
        ND_ROW=len(row_dims),
        NUM_BLOCKS=num_blocks,
        BLOCK=block,
    )
    return out
