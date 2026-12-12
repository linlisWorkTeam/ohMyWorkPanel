import torch
import triton
import triton.language as tl


@triton.jit
def _rotate(X, C, S, Y, shape: tl.constexpr, xs: tl.constexpr,
            cs: tl.constexpr, ss: tl.constexpr, sequence_axis: tl.constexpr,
            interleaved: tl.constexpr, work: tl.constexpr, block: tl.constexpr):
    i = tl.program_id(0) * block + tl.arange(0, block)
    b, a, n, d = shape
    col = i % d
    j = i // d % n
    k = i // (d * n) % a
    batch = i // (d * n * a)
    seq = k if sequence_axis == 1 else j
    mask = batch < b
    if interleaved:
        partner = col ^ 1
        coefficient = col // 2
        negative = col % 2 == 0
    else:
        coefficient = col % (d // 2)
        partner = (col + d // 2) % d
        negative = col < d // 2
    base = batch * xs[0] + k * xs[1] + j * xs[2]
    x = tl.load(X + base + col * xs[3], mask, 0).to(work)
    r = tl.load(X + base + partner * xs[3], mask, 0).to(work)
    c = tl.load(C + batch * cs[0] + seq * cs[1] + coefficient * cs[2], mask, 0).to(work)
    s = tl.load(S + batch * ss[0] + seq * ss[1] + coefficient * ss[2], mask, 0).to(work)
    tl.store(Y + i, x * c + tl.where(negative, -r, r) * s, mask)


def apply_rotary_pos_emb(query, key, cos, sin, layout=0, rotaryMode='half'):
    work = tl.float64 if query.dtype == torch.float64 else tl.float32
    dtype = query.dtype

    def strides(table):
        return (table.stride(0) if table.ndim == 3 and table.shape[0] > 1 else 0,
                table.stride(-2) if table.shape[-2] > 1 else 0, table.stride(-1))

    outputs = []
    for x in (query, key):
        out = torch.empty(x.shape, dtype=dtype, device=x.device)
        if x.numel():
            _rotate[(triton.cdiv(x.numel(), 256),)](
                x, cos, sin, out, tuple(x.shape), x.stride(), strides(cos),
                strides(sin), 2 if layout == 1 else 1, rotaryMode == 'interleaved',
                work, 256, enable_fp_fusion=False)
        outputs.append(out)
    return tuple(outputs)
