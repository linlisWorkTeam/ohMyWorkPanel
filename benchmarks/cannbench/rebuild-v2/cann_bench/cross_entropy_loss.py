import torch
import triton
import triton.language as tl

from ._r1_a_common import cvt_out, kind_of, linear_to_offset, next_pow2, product

SUPPORTED_FLOAT = (torch.float16, torch.bfloat16, torch.float32)
_SUPPORTED_TARGET_INT = (torch.int32, torch.int64)
_CHUNK = 2048


@triton.jit
def _ce_row_kernel(
    x_ptr,
    t_ptr,
    loss_ptr,
    valid_ptr,
    c_len,
    row_dims,
    x_row_strides,
    t_row_strides,
    axis_stride,
    ignore_index,
    SOFT: tl.constexpr,
    ND_ROW: tl.constexpr,
    NUM_BLOCKS: tl.constexpr,
    BLOCK: tl.constexpr,
):
    pid = tl.program_id(0)
    base = linear_to_offset(pid, row_dims, x_row_strides, ND_ROW)

    run_max = tl.full((), float("-inf"), dtype=tl.float32)
    for b in tl.static_range(NUM_BLOCKS):
        pos = b * BLOCK + tl.arange(0, BLOCK)
        valid = pos < c_len
        vals = tl.load(
            x_ptr + base + pos.to(tl.int64) * axis_stride,
            mask=valid,
            other=float("-inf"),
        ).to(tl.float32)
        run_max = tl.maximum(run_max, tl.max(tl.where(valid, vals, float("-inf")), axis=0))

    run_sum = tl.zeros((), dtype=tl.float32)
    for b in tl.static_range(NUM_BLOCKS):
        pos = b * BLOCK + tl.arange(0, BLOCK)
        valid = pos < c_len
        vals = tl.load(
            x_ptr + base + pos.to(tl.int64) * axis_stride, mask=valid, other=0.0
        ).to(tl.float32)
        run_sum += tl.sum(tl.where(valid, tl.exp(vals - run_max), 0.0), axis=0)
    lse = run_max + tl.log(run_sum)

    t_base = linear_to_offset(pid, row_dims, t_row_strides, ND_ROW)
    if SOFT:
        sum_t = tl.zeros((), dtype=tl.float32)
        sum_tx = tl.zeros((), dtype=tl.float32)
        for b in tl.static_range(NUM_BLOCKS):
            pos = b * BLOCK + tl.arange(0, BLOCK)
            valid = pos < c_len
            xv = tl.load(
                x_ptr + base + pos.to(tl.int64) * axis_stride, mask=valid, other=0.0
            ).to(tl.float32)
            tv = tl.load(
                t_ptr + t_base + pos.to(tl.int64) * axis_stride, mask=valid, other=0.0
            ).to(tl.float32)
            sum_t += tl.sum(tl.where(valid, tv, 0.0), axis=0)
            sum_tx += tl.sum(tl.where(valid, tv * xv, 0.0), axis=0)
        loss = lse * sum_t - sum_tx
        valid_row = 1.0
    else:
        tgt = tl.load(t_ptr + t_base).to(tl.int64)
        ignored = tgt == ignore_index
        safe_tgt = tl.where(ignored, 0, tgt)
        tgt_logit = tl.load(x_ptr + base + safe_tgt * axis_stride).to(tl.float32)
        loss = lse - tgt_logit
        valid_row = tl.where(ignored, 0.0, 1.0)
        loss = tl.where(ignored, 0.0, loss)

    tl.store(loss_ptr + pid, loss)
    tl.store(valid_ptr + pid, valid_row)


@triton.jit
def _ce_cast_kernel(loss_ptr, out_ptr, n, OUT_KIND: tl.constexpr, BLOCK: tl.constexpr):
    pid = tl.program_id(0)
    offsets = pid * BLOCK + tl.arange(0, BLOCK)
    mask = offsets < n
    loss = tl.load(loss_ptr + offsets, mask=mask)
    tl.store(out_ptr + offsets, cvt_out(loss, OUT_KIND), mask=mask)


@triton.jit
def _ce_reduce_kernel(
    loss_ptr,
    valid_ptr,
    out_ptr,
    n,
    MEAN: tl.constexpr,
    OUT_KIND: tl.constexpr,
    BLOCK: tl.constexpr,
):
    total_loss = tl.zeros((), dtype=tl.float32)
    total_valid = tl.zeros((), dtype=tl.float32)
    num_blocks = tl.cdiv(n, BLOCK)
    b = 0
    while b < num_blocks:
        pos = b * BLOCK + tl.arange(0, BLOCK)
        mask = pos < n
        loss = tl.load(loss_ptr + pos, mask=mask, other=0.0)
        valid = tl.load(valid_ptr + pos, mask=mask, other=0.0)
        total_loss += tl.sum(loss, axis=0)
        total_valid += tl.sum(valid, axis=0)
        b += 1
    if MEAN:
        result = total_loss / total_valid
    else:
        result = total_loss
    tl.store(out_ptr, cvt_out(result, OUT_KIND))


def cross_entropy_loss(
    input: torch.Tensor,
    target: torch.Tensor,
    reduction: str = "mean",
    ignore_index: int = -100,
) -> torch.Tensor:
    if not isinstance(input, torch.Tensor) or not isinstance(target, torch.Tensor):
        raise TypeError("input and target must be torch.Tensors")
    if input.dtype not in SUPPORTED_FLOAT:
        raise TypeError(f"unsupported input dtype {input.dtype}")
    if reduction not in ("none", "mean", "sum"):
        raise ValueError(f"unsupported reduction {reduction!r}")
    ndim = input.dim()
    if ndim < 2:
        raise ValueError("cross_entropy_loss requires rank >= 2 (N, C, ...)")

    shape = tuple(input.shape)
    strides = tuple(input.stride())
    c_len = shape[1]
    row_shape = shape[:1] + shape[2:]
    row_dims = tuple(reversed(row_shape))
    x_row_strides = tuple(reversed(strides[:1] + strides[2:]))
    axis_stride = strides[1]
    rows = product(row_shape)

    soft = target.is_floating_point()
    if soft:
        if tuple(target.shape) != shape:
            raise ValueError("soft labels must have the same shape as input")
        if target.dtype not in SUPPORTED_FLOAT:
            raise TypeError(f"unsupported target dtype {target.dtype}")
        t_row_strides = tuple(reversed(strides[:1] + strides[2:]))
        t_strides = strides
    else:
        if target.dtype not in _SUPPORTED_TARGET_INT:
            raise TypeError(f"unsupported target dtype {target.dtype}")
        if tuple(target.shape) != row_shape:
            raise ValueError(
                f"hard target shape {tuple(target.shape)} does not match {row_shape}"
            )
        t_row_strides = tuple(reversed(target.stride()))

    out_kind = kind_of(input.dtype)

    loss_buf = torch.empty(rows, dtype=torch.float32, device=input.device)
    valid_buf = torch.empty(rows, dtype=torch.float32, device=input.device)
    if rows > 0 and c_len > 0:
        block = min(_CHUNK, next_pow2(c_len))
        num_blocks = (c_len + block - 1) // block
        _ce_row_kernel[(rows,)](
            input,
            target,
            loss_buf,
            valid_buf,
            c_len,
            row_dims,
            x_row_strides,
            t_row_strides,
            axis_stride,
            int(ignore_index),
            SOFT=soft,
            ND_ROW=len(row_dims),
            NUM_BLOCKS=num_blocks,
            BLOCK=block,
            enable_fp_fusion=False,
        )

    if reduction == "none":
        out = torch.empty(row_shape, dtype=input.dtype, device=input.device)
        n = rows
        if n > 0:
            block = min(_CHUNK, next_pow2(n))
            grid = (triton.cdiv(n, block),)
            _ce_cast_kernel[grid](loss_buf, out, n, OUT_KIND=out_kind, BLOCK=block)
        return out

    out = torch.empty((), dtype=input.dtype, device=input.device)
    block = 1024
    _ce_reduce_kernel[(1,)](
        loss_buf,
        valid_buf,
        out,
        rows,
        MEAN=(reduction == "mean"),
        OUT_KIND=out_kind,
        BLOCK=block,
        enable_fp_fusion=False,
    )
    return out
