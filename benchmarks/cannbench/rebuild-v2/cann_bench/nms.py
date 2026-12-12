"""NMS: greedy non-maximum suppression with a real Triton IoU/selection path.

The IoU matrix and each box's score rank are produced by a Triton row kernel;
a single Triton program then performs the inherently sequential greedy pick
using the precomputed matrix.  Host code only allocates buffers and syncs the
final keep count for the output slice (dynamic count metadata).
"""

import torch
import triton
import triton.language as tl

_BLOCK = 256


@triton.jit
def _iou_rank_kernel(
    boxes_ptr,
    scores_ptr,
    iou_ptr,
    rank_ptr,
    N,
    bs0,
    bs1,
    NBLK: tl.constexpr,
    BLOCK: tl.constexpr,
):
    i = tl.program_id(0)
    xi1 = tl.load(boxes_ptr + i * bs0).to(tl.float32)
    yi1 = tl.load(boxes_ptr + i * bs0 + bs1).to(tl.float32)
    xi2 = tl.load(boxes_ptr + i * bs0 + 2 * bs1).to(tl.float32)
    yi2 = tl.load(boxes_ptr + i * bs0 + 3 * bs1).to(tl.float32)
    area_i = (xi2 - xi1) * (yi2 - yi1)
    si = tl.load(scores_ptr + i).to(tl.float32)

    rank = 0
    j0 = tl.arange(0, BLOCK)
    for blk in range(0, NBLK):
        j = blk * BLOCK + j0
        m = j < N
        xj1 = tl.load(boxes_ptr + j * bs0, mask=m, other=0.0).to(tl.float32)
        yj1 = tl.load(boxes_ptr + j * bs0 + bs1, mask=m, other=0.0).to(tl.float32)
        xj2 = tl.load(boxes_ptr + j * bs0 + 2 * bs1, mask=m, other=0.0).to(tl.float32)
        yj2 = tl.load(boxes_ptr + j * bs0 + 3 * bs1, mask=m, other=0.0).to(tl.float32)
        sj = tl.load(scores_ptr + j, mask=m, other=0.0).to(tl.float32)
        # Deterministic rank: higher score, ties broken by lower flat index.
        higher = (sj > si) | ((sj == si) & (j < i))
        rank += tl.sum(tl.where(higher & m, 1, 0)).to(tl.int32)

        iw = tl.minimum(xi2, xj2) - tl.maximum(xi1, xj1)
        ih = tl.minimum(yi2, yj2) - tl.maximum(yi1, yj1)
        iw = tl.maximum(iw, 0.0)
        ih = tl.maximum(ih, 0.0)
        area_j = (xj2 - xj1) * (yj2 - yj1)
        inter = iw * ih
        iou = inter / (area_i + area_j - inter + 1e-6)
        tl.store(iou_ptr + i * N + j, iou, mask=m)

    tl.store(rank_ptr + i, rank)


@triton.jit
def _select_kernel(
    iou_ptr,
    rank_ptr,
    out_ptr,
    count_ptr,
    N,
    THR,
    NSTEPS: tl.constexpr,
    BLOCK: tl.constexpr,
):
    offs = tl.arange(0, BLOCK)
    valid = offs < N
    rank = tl.load(rank_ptr + offs, mask=valid, other=-1)
    sup = tl.zeros((BLOCK,), dtype=tl.int32)
    keep_count = 0

    for step in range(0, NSTEPS):
        cand = tl.max(tl.where(rank == step, offs + 1, 0)) - 1
        was = tl.sum(tl.where(offs == cand, sup, 0)).to(tl.int32)
        # Golden suppresses on NOT(iou <= thr), so NaN IoU suppresses too.
        row = tl.load(iou_ptr + cand * N + offs, mask=valid, other=0.0)
        newsup = tl.where(row <= THR, 0, 1)
        keep = (was == 0) & (keep_count < N)
        sup = sup | tl.where(keep, newsup, 0)
        tl.store(out_ptr + keep_count, cand.to(tl.int64), mask=keep)
        keep_count += tl.where(keep, 1, 0)

    tl.store(count_ptr, keep_count)


def nms(
    boxes: torch.Tensor,
    scores: torch.Tensor,
    iou_threshold: float,
) -> torch.Tensor:
    if boxes.dim() != 2 or boxes.shape[1] != 4:
        raise ValueError("boxes must be [N,4]")
    if scores.dim() != 1 or scores.shape[0] != boxes.shape[0]:
        raise ValueError("scores must be [N]")
    n = boxes.shape[0]
    if n == 0:
        return torch.empty((0,), dtype=torch.int64, device=boxes.device)

    iou = torch.empty((n, n), dtype=torch.float32, device=boxes.device)
    rank = torch.empty((n,), dtype=torch.int32, device=boxes.device)
    out = torch.empty((n,), dtype=torch.int64, device=boxes.device)
    count = torch.empty((1,), dtype=torch.int32, device=boxes.device)

    _iou_rank_kernel[(n,)](
        boxes,
        scores,
        iou,
        rank,
        n,
        boxes.stride(0),
        boxes.stride(1),
        NBLK=triton.cdiv(n, _BLOCK),
        BLOCK=_BLOCK,
    )

    block = triton.next_power_of_2(n)
    _select_kernel[(1,)](
        iou,
        rank,
        out,
        count,
        n,
        float(iou_threshold),
        NSTEPS=n,
        BLOCK=block,
    )
    m = int(count.item())
    return out[:m]
