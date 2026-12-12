import torch

from ._r2_a_matmul import matmul


def grouped_matmul(x, weight, bias=None, group_list=None, split_item=0,
                   transpose_weight=False):
    m, k = x.shape
    experts = weight.size(0)
    n = weight.size(1 if transpose_weight else 2)
    assert weight.size(2 if transpose_weight else 1) == k
    ws = weight.stride()
    if transpose_weight:
        ws = (ws[0], ws[2], ws[1])
    y = torch.empty((m, n), dtype=x.dtype, device=x.device)
    ends = None
    if isinstance(group_list, torch.Tensor):
        assert group_list.numel() == experts
        if split_item in (0, 1):
            ends = [int(group_list[i].item()) for i in range(experts)]
        launch = [(0, m, weight, bias)]
        groups = experts
        stride = group_list.stride(0)
    else:
        ends = list(group_list)
        assert len(ends) == experts
        launch = [(s, e, weight[g], bias[g] if bias is not None else None)
                  for g, (s, e) in enumerate(zip([0, *ends[:-1]], ends))]
        groups, stride = 0, 0
        group_list = None
    if ends is not None:
        assert ends[-1] == m
    for start, end, w, b in launch:
        if end > start and n:
            matmul[((end - start) * n,)](
                x, w, None, None, None, b, y, group_list, (), x.stride(), ws,
                (), (), (), (bias.stride() if groups else (0, bias.stride(-1)))
                if bias is not None else (), (), (), end - start, n, k, 32, 0,
                False, False, 2 if b is not None else 0, start, groups, stride,
                enable_fp_fusion=False,
            )
    if split_item in (0, 1):
        return [y[s:e] for s, e in zip([0, *ends[:-1]], ends)]
    return [y]
