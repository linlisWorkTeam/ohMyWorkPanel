import torch
import triton
import triton.language as tl

from ._r1_a_common import next_pow2

SUPPORTED = (torch.bfloat16, torch.float16, torch.float32)
_BLOCK_V = 16


@triton.jit
def _lce_token_kernel(
    h_ptr,
    w_ptr,
    lab_ptr,
    loss_ptr,
    valid_ptr,
    H,
    V,
    h_stride0,
    h_stride1,
    w_stride0,
    w_stride1,
    lab_stride,
    ignore_index,
    BLOCK_V: tl.constexpr,
    BLOCK_H: tl.constexpr,
    NUM_HB: tl.constexpr,
):
    t = tl.program_id(0)
    base_h = t * h_stride0
    label = tl.load(lab_ptr + t * lab_stride).to(tl.int64)
    ignored = label == ignore_index
    safe_label = tl.where(ignored, 0, label)

    target = tl.zeros((), dtype=tl.float32)
    for hb in tl.static_range(NUM_HB):
        hp = hb * BLOCK_H + tl.arange(0, BLOCK_H)
        hmask = hp < H
        hv = tl.load(h_ptr + base_h + hp.to(tl.int64) * h_stride1, mask=hmask, other=0.0).to(tl.float32)
        wv = tl.load(
            w_ptr + safe_label * w_stride0 + hp.to(tl.int64) * w_stride1,
            mask=hmask,
            other=0.0,
        ).to(tl.float32)
        target += tl.sum(tl.where(hmask, hv * wv, 0.0), axis=0)

    run_max = tl.full((), float("-inf"), dtype=tl.float32)
    run_sum = tl.zeros((), dtype=tl.float32)
    vb = 0
    while vb * BLOCK_V < V:
        vp = vb * BLOCK_V + tl.arange(0, BLOCK_V)
        vmask = vp < V
        acc = tl.zeros((BLOCK_V,), dtype=tl.float32)
        for hb in tl.static_range(NUM_HB):
            hp = hb * BLOCK_H + tl.arange(0, BLOCK_H)
            hmask = hp < H
            hv = tl.load(
                h_ptr + base_h + hp.to(tl.int64) * h_stride1, mask=hmask, other=0.0
            ).to(tl.float32)
            woff = vp[:, None].to(tl.int64) * w_stride0 + hp[None, :].to(tl.int64) * w_stride1
            wmask = vmask[:, None] & hmask[None, :]
            wv = tl.load(w_ptr + woff, mask=wmask, other=0.0).to(tl.float32)
            acc += tl.sum(hv[None, :] * wv, axis=1)
        acc = tl.where(vmask, acc, float("-inf"))
        block_max = tl.max(acc, axis=0)
        new_max = tl.maximum(run_max, block_max)
        run_sum = run_sum * tl.exp(run_max - new_max) + tl.sum(
            tl.where(vmask, tl.exp(acc - new_max), 0.0), axis=0
        )
        run_max = new_max
        vb += 1

    lse = run_max + tl.log(run_sum)
    loss = lse - target
    loss = tl.where(ignored, 0.0, loss)
    valid = tl.where(ignored, 0.0, 1.0)
    tl.store(loss_ptr + t, loss)
    tl.store(valid_ptr + t, valid)


@triton.jit
def _lce_reduce_kernel(
    loss_ptr, valid_ptr, out_ptr, n, MEAN: tl.constexpr, BLOCK: tl.constexpr
):
    total = tl.zeros((), dtype=tl.float32)
    count = tl.zeros((), dtype=tl.float32)
    num_blocks = tl.cdiv(n, BLOCK)
    b = 0
    while b < num_blocks:
        pos = b * BLOCK + tl.arange(0, BLOCK)
        mask = pos < n
        loss = tl.load(loss_ptr + pos, mask=mask, other=0.0)
        valid = tl.load(valid_ptr + pos, mask=mask, other=0.0)
        total += tl.sum(loss, axis=0)
        count += tl.sum(valid, axis=0)
        b += 1
    if MEAN:
        result = total / count
    else:
        result = total
    tl.store(out_ptr, result)


def linear_cross_entropy(
    hidden: torch.Tensor,
    weight: torch.Tensor,
    labels: torch.Tensor,
    reduction: str = "mean",
    ignore_index: int = -100,
) -> torch.Tensor:
    if not isinstance(hidden, torch.Tensor) or not isinstance(weight, torch.Tensor):
        raise TypeError("hidden and weight must be torch.Tensors")
    if not isinstance(labels, torch.Tensor):
        raise TypeError("labels must be a torch.Tensor")
    if hidden.dtype not in SUPPORTED or weight.dtype not in SUPPORTED:
        raise TypeError(f"unsupported hidden/weight dtype {hidden.dtype}/{weight.dtype}")
    if hidden.dtype != weight.dtype:
        raise TypeError("hidden and weight must have the same dtype")
    if labels.dtype not in (torch.int32, torch.int64):
        raise TypeError(f"unsupported labels dtype {labels.dtype}")
    if reduction not in ("mean", "sum"):
        raise ValueError(f"unsupported reduction {reduction!r}")
    if hidden.dim() != 2 or weight.dim() != 2:
        raise ValueError("hidden and weight must be 2-D")
    if labels.dim() != 1:
        raise ValueError("labels must be 1-D")
    T, H = hidden.shape
    V, Hw = weight.shape
    if H != Hw:
        raise ValueError("hidden/weight hidden sizes differ")
    if labels.shape[0] != T:
        raise ValueError("labels length must equal hidden rows")

    loss_buf = torch.empty(T, dtype=torch.float32, device=hidden.device)
    valid_buf = torch.empty(T, dtype=torch.float32, device=hidden.device)
    if T > 0 and V > 0:
        block_h = min(256, next_pow2(max(H, 1)))
        num_hb = (H + block_h - 1) // block_h
        _lce_token_kernel[(T,)](
            hidden,
            weight,
            labels,
            loss_buf,
            valid_buf,
            H,
            V,
            hidden.stride(0),
            hidden.stride(1),
            weight.stride(0),
            weight.stride(1),
            labels.stride(0),
            int(ignore_index),
            BLOCK_V=_BLOCK_V,
            BLOCK_H=block_h,
            NUM_HB=num_hb,
            enable_fp_fusion=False,
        )

    out = torch.empty((1,), dtype=torch.float32, device=hidden.device)
    _lce_reduce_kernel[(1,)](
        loss_buf,
        valid_buf,
        out,
        T,
        MEAN=(reduction == "mean"),
        BLOCK=1024,
        enable_fp_fusion=False,
    )
    return out
