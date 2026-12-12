"""FusedCausalConv1d: causal depthwise conv with running/APC cache state.

Basic but real Triton implementation of the public contract:

* 2D (tokens, dim) or 3D (batch, seq, dim) input;
* running cache (last ``state_len`` values of cached_state + x) written back
  into ``conv_states`` at ``cache_indices`` slots;
* APC prefix-block cache writes when block_idx_first/last_scheduled_token are
  supplied;
* Pangu-v2 mode ``conv_mode=1`` zeroes the first ``width-1-num_computed``
  outputs; optional residual and silu activation;
* pad_slot_id batches are skipped (their cache is untouched and the output
  rows stay zero, matching the golden's zeros_like output);
* ``inplace=True`` copies the computed rows back into ``x`` with a separate
  Triton copy kernel, so no block ever reads a partially overwritten input.

Unverified: only reduced shapes were run on the CPU interpreter; the full APC
block-table matrix, large head dims and 950DT behaviour are not verified.
"""

import torch
import triton
import triton.language as tl

from ._r1_b_common import float_kind, round_float, store_float

_BT = 8
_BD = 64


@triton.jit
def _load_virtual(
    conv_ptr,
    x_ptr,
    read_line,
    p,
    d,
    state_used,
    start,
    total,
    ntok,
    zero_state,
    S,
    cs0,
    cs1,
    cs2,
    xs0,
    xs1,
    xs2,
    X3D: tl.constexpr,
    mask,
):
    """Value of padded_input[p] where padded = [cached_state, seq_x]."""
    in_state = p < state_used
    ok_state = mask & in_state & (p >= 0) & (p < total)
    ps = tl.minimum(tl.maximum(p, 0), tl.maximum(state_used - 1, 0))
    sv = tl.load(
        conv_ptr + read_line * cs0 + ps * cs1 + d * cs2, mask=ok_state, other=0.0
    ).to(tl.float32)
    sv = tl.where(zero_state, 0.0, sv)

    row = start + (p - state_used)
    ok_x = mask & (~in_state) & (p >= state_used) & (p < total) & (row >= 0)
    rows = tl.minimum(tl.maximum(row, 0), tl.maximum(ntok - 1, 0))
    if X3D:
        bb = rows // S
        ss = rows % S
        xoff = bb * xs0 + ss * xs1 + d * xs2
    else:
        xoff = rows * xs0 + d * xs2
    xv = tl.load(x_ptr + xoff, mask=ok_x, other=0.0).to(tl.float32)
    return tl.where(in_state, sv, xv)


@triton.jit
def _conv_kernel(
    x_ptr,
    w_ptr,
    conv_ptr,
    qsl_ptr,
    cache_ptr,
    accepted_ptr,
    computed_ptr,
    first_ptr,
    last_ptr,
    init_ptr,
    y_ptr,
    B,
    D,
    S,
    state_len,
    ntok,
    pad_id,
    xs0,
    xs1,
    xs2,
    cs0,
    cs1,
    cs2,
    ca0,
    ca1,
    ws0,
    ws1,
    ys0,
    ys1,
    ys2,
    PAD_ID: tl.constexpr,
    BSIZE: tl.constexpr,
    WIDTH: tl.constexpr,
    X3D: tl.constexpr,
    HAS_QSL: tl.constexpr,
    HAS_CACHE: tl.constexpr,
    HAS_ACCEPT: tl.constexpr,
    HAS_COMPUTED: tl.constexpr,
    HAS_APC: tl.constexpr,
    CONV_MODE: tl.constexpr,
    RESIDUAL: tl.constexpr,
    ACT_SILU: tl.constexpr,
    KIND: tl.constexpr,
    BT: tl.constexpr,
    BD: tl.constexpr,
):
    b = tl.program_id(0)
    tt = tl.program_id(1)
    dt = tl.program_id(2)
    d = dt * BD + tl.arange(0, BD)
    dmask = d < D
    dcl = tl.minimum(d, D - 1)

    if HAS_QSL:
        start = tl.load(qsl_ptr + b).to(tl.int32)
        end = tl.load(qsl_ptr + b + 1).to(tl.int32)
        seq = end - start
    else:
        start = b * S
        seq = S

    if HAS_CACHE:
        if HAS_APC:
            idx_last = tl.load(last_ptr + b).to(tl.int32)
            read_line = tl.load(cache_ptr + b * ca0 + tl.load(init_ptr + b) * ca1)
            write_line = tl.load(cache_ptr + b * ca0 + idx_last * ca1)
        else:
            read_line = tl.load(cache_ptr + b * ca0)
            write_line = read_line
    else:
        read_line = b
        write_line = b

    if HAS_COMPUTED:
        nc = tl.load(computed_ptr + b).to(tl.int32)
        zero_state = nc == 0
    else:
        nc = 0
        zero_state = False

    if HAS_ACCEPT:
        offset = tl.load(accepted_ptr + b).to(tl.int32) - 1
    else:
        offset = state_len - (WIDTH - 1)
    offset = tl.where(zero_state, 0, offset)

    state_used = offset + WIDTH - 1
    total = state_used + seq
    skip = read_line == PAD_ID
    read_line = tl.where(skip, 0, read_line)

    t = tt * BT + tl.arange(0, BT)
    dvec = d[None, :]
    dcl = tl.minimum(dvec, D - 1)
    tvec = t[:, None]
    mask2 = (t < seq)[:, None] & dmask[None, :]

    acc = tl.zeros((BT, BD), dtype=tl.float32)
    for k in range(0, WIDTH):
        p = offset + tvec + k
        v = _load_virtual(
            conv_ptr, x_ptr, read_line, p, dcl, state_used, start, total,
            ntok, zero_state, S, cs0, cs1, cs2, xs0, xs1, xs2, X3D, mask2,
        )
        wgt = tl.load(
            w_ptr + k * ws0 + dcl * ws1, mask=dmask[None, :], other=0.0
        ).to(tl.float32)
        acc += v * wgt

    if CONV_MODE == 1:
        reset = (WIDTH - 1) - nc
        reset = tl.minimum(tl.maximum(reset, 0), seq)
        acc = tl.where(tvec < reset, 0.0, acc)

    # The golden materialises the conv result in the input dtype before adding
    # the residual, so emulate that intermediate rounding.
    if KIND != 2:
        acc = round_float(acc, KIND)

    if RESIDUAL:
        row = start + tvec
        rows = tl.minimum(tl.maximum(row, 0), tl.maximum(ntok - 1, 0))
        if X3D:
            bb = rows // S
            ss = rows % S
            xoff = bb * xs0 + ss * xs1 + dcl * xs2
        else:
            xoff = rows * xs0 + dcl * xs2
        uv = tl.load(x_ptr + xoff, mask=mask2, other=0.0).to(tl.float32)
        acc = acc + uv
        if KIND != 2:
            acc = round_float(acc, KIND)

    if ACT_SILU:
        acc = acc * tl.sigmoid(acc)

    acc = tl.where(skip, 0.0, acc)
    tsafe = tl.minimum(tl.maximum(tvec, 0), tl.maximum(seq - 1, 0))
    if X3D:
        row = start + tsafe
        bb = row // S
        ss = row % S
        yoff = bb * ys0 + ss * ys1 + dcl * ys2
    else:
        yoff = (start + tsafe) * ys0 + dcl * ys2
    store_float(y_ptr, yoff, acc, mask2, KIND)


@triton.jit
def _cache_write_kernel(
    conv_ptr,
    x_ptr,
    qsl_ptr,
    cache_ptr,
    accepted_ptr,
    computed_ptr,
    last_ptr,
    init_ptr,
    B,
    D,
    S,
    state_len,
    ntok,
    pad_id,
    xs0,
    xs1,
    xs2,
    cs0,
    cs1,
    cs2,
    ca0,
    ca1,
    PAD_ID: tl.constexpr,
    WIDTH: tl.constexpr,
    STATE_LEN: tl.constexpr,
    X3D: tl.constexpr,
    HAS_QSL: tl.constexpr,
    HAS_CACHE: tl.constexpr,
    HAS_ACCEPT: tl.constexpr,
    HAS_COMPUTED: tl.constexpr,
    HAS_APC: tl.constexpr,
    CKIND: tl.constexpr,
    BD: tl.constexpr,
):
    b = tl.program_id(0)
    dt = tl.program_id(1)
    d = dt * BD + tl.arange(0, BD)
    dmask = d < D
    dcl = tl.minimum(d, D - 1)

    if HAS_QSL:
        start = tl.load(qsl_ptr + b).to(tl.int32)
        end = tl.load(qsl_ptr + b + 1).to(tl.int32)
        seq = end - start
    else:
        start = b * S
        seq = S

    if HAS_CACHE:
        if HAS_APC:
            idx_last = tl.load(last_ptr + b).to(tl.int32)
            read_line = tl.load(cache_ptr + b * ca0 + tl.load(init_ptr + b) * ca1)
            write_line = tl.load(cache_ptr + b * ca0 + idx_last * ca1)
        else:
            read_line = tl.load(cache_ptr + b * ca0)
            write_line = read_line
    else:
        read_line = b
        write_line = b

    if HAS_COMPUTED:
        nc = tl.load(computed_ptr + b).to(tl.int32)
        zero_state = nc == 0
    else:
        nc = 0
        zero_state = False
    if HAS_ACCEPT:
        offset = tl.load(accepted_ptr + b).to(tl.int32) - 1
    else:
        offset = state_len - (WIDTH - 1)
    offset = tl.where(zero_state, 0, offset)

    state_used = offset + WIDTH - 1
    total = state_used + seq
    cache_len = tl.minimum(state_len, total)
    skip = read_line == PAD_ID
    read_line = tl.where(skip, 0, read_line)
    write_safe = tl.where(skip, 0, write_line)

    for i in range(0, STATE_LEN):
        p = total - state_len + i
        active = (i >= state_len - cache_len) & (~skip) & (p >= 0) & (p < total)
        v = _load_virtual(
            conv_ptr, x_ptr, read_line, p, dcl, state_used, start, total,
            ntok, zero_state, S, cs0, cs1, cs2, xs0, xs1, xs2, X3D, active & dmask,
        )
        store_float(
            conv_ptr,
            write_safe * cs0 + i * cs1 + dcl * cs2,
            v,
            active & dmask,
            CKIND,
        )


@triton.jit
def _apc_write_kernel(
    conv_ptr,
    x_ptr,
    qsl_ptr,
    cache_ptr,
    accepted_ptr,
    computed_ptr,
    first_ptr,
    last_ptr,
    init_ptr,
    B,
    D,
    S,
    state_len,
    ntok,
    xs0,
    xs1,
    xs2,
    cs0,
    cs1,
    cs2,
    ca0,
    ca1,
    PAD_ID: tl.constexpr,
    BSIZE: tl.constexpr,
    WIDTH: tl.constexpr,
    X3D: tl.constexpr,
    HAS_QSL: tl.constexpr,
    HAS_ACCEPT: tl.constexpr,
    HAS_COMPUTED: tl.constexpr,
    MAX_CHUNKS: tl.constexpr,
    CKIND: tl.constexpr,
    BD: tl.constexpr,
):
    b = tl.program_id(0)
    dt = tl.program_id(1)
    d = dt * BD + tl.arange(0, BD)
    dmask = d < D
    dcl = tl.minimum(d, D - 1)

    if HAS_QSL:
        start = tl.load(qsl_ptr + b).to(tl.int32)
        end = tl.load(qsl_ptr + b + 1).to(tl.int32)
        seq = end - start
    else:
        start = b * S
        seq = S

    idx_first = tl.load(first_ptr + b).to(tl.int32)
    idx_last = tl.load(last_ptr + b).to(tl.int32)
    read_line = tl.load(cache_ptr + b * ca0 + tl.load(init_ptr + b) * ca1)
    skip = read_line == PAD_ID
    read_line = tl.where(skip, 0, read_line)
    n_block = idx_last - idx_first

    if HAS_COMPUTED:
        nc = tl.load(computed_ptr + b).to(tl.int32)
        zero_state = nc == 0
    else:
        nc = 0
        zero_state = False
    if HAS_ACCEPT:
        offset = tl.load(accepted_ptr + b).to(tl.int32) - 1
    else:
        offset = state_len - (WIDTH - 1)
    offset = tl.where(zero_state, 0, offset)

    state_used = offset + WIDTH - 1
    total = state_used + seq

    # Python-style (non-negative) modulo for the block-offset arithmetic.
    token_off = nc % BSIZE
    token_off = tl.where(token_off < 0, token_off + BSIZE, token_off)
    completed_off = BSIZE - token_off
    seq_end = (seq - completed_off) % BSIZE
    seq_end = tl.where(seq_end < 0, seq_end + BSIZE, seq_end)
    last_full = seq - seq_end
    last_full = tl.where(seq_end == 0, last_full - BSIZE, last_full)

    for chunk in range(0, MAX_CHUNKS):
        active = (chunk < n_block) & (~skip)
        boundary = last_full - (n_block - chunk - 1) * BSIZE
        write_line = tl.load(
            cache_ptr + b * ca0 + (idx_first + chunk) * ca1, mask=active, other=0
        )
        write_safe = tl.where(active, write_line, 0)
        for j in range(0, WIDTH - 1):
            src = boundary + j
            p = offset + src
            ok = active & dmask & (boundary > 0) & (p >= 0) & (p < total)
            v = _load_virtual(
                conv_ptr, x_ptr, read_line, p, dcl, state_used, start, total,
                ntok, zero_state, S, cs0, cs1, cs2, xs0, xs1, xs2, X3D, ok,
            )
            store_float(
                conv_ptr,
                write_safe * cs0
                + (state_len - (WIDTH - 1) + j) * cs1
                + dcl * cs2,
                v,
                ok,
                CKIND,
            )


@triton.jit
def _copy_inplace_kernel(
    src_ptr,
    dst_ptr,
    qsl_ptr,
    cache_ptr,
    init_ptr,
    B,
    D,
    S,
    ntok,
    s0,
    s1,
    s2,
    cs0,
    cs1,
    PAD_ID: tl.constexpr,
    X3D: tl.constexpr,
    HAS_QSL: tl.constexpr,
    HAS_CACHE: tl.constexpr,
    HAS_APC: tl.constexpr,
    BT: tl.constexpr,
    BD: tl.constexpr,
):
    b = tl.program_id(0)
    tt = tl.program_id(1)
    dt = tl.program_id(2)
    d = dt * BD + tl.arange(0, BD)
    dmask = d < D
    dcl = tl.minimum(d, D - 1)
    if HAS_QSL:
        start = tl.load(qsl_ptr + b).to(tl.int32)
        end = tl.load(qsl_ptr + b + 1).to(tl.int32)
        seq = end - start
    else:
        start = b * S
        seq = S
    if HAS_CACHE:
        if HAS_APC:
            read_line = tl.load(cache_ptr + b * cs0 + tl.load(init_ptr + b) * cs1)
        else:
            read_line = tl.load(cache_ptr + b * cs0)
    else:
        read_line = b
    skip = read_line == PAD_ID
    read_line = tl.where(skip, 0, read_line)

    t = tt * BT + tl.arange(0, BT)
    mask = (t < seq)[:, None] & dmask[None, :] & (~skip)
    tsafe = tl.minimum(tl.maximum(t, 0), tl.maximum(seq - 1, 0))
    row = start + tsafe[:, None]
    rows = tl.minimum(tl.maximum(row, 0), tl.maximum(ntok - 1, 0))
    if X3D:
        bb = rows // S
        ss = rows % S
        off = bb * s0 + ss * s1 + dcl[None, :] * s2
    else:
        off = rows * s0 + dcl[None, :] * s2
    v = tl.load(src_ptr + off, mask=mask, other=0.0)
    tl.store(dst_ptr + off, v, mask=mask)


@triton.jit
def _zero_kernel(ptr, n, BLOCK: tl.constexpr):
    pid = tl.program_id(0)
    offs = pid * BLOCK + tl.arange(0, BLOCK)
    tl.store(ptr + offs, 0.0, mask=offs < n)


def fused_causal_conv1d(
    x: torch.Tensor,
    weight: torch.Tensor,
    conv_states: torch.Tensor,
    query_start_loc: torch.Tensor = None,
    cache_indices: torch.Tensor = None,
    num_accepted_tokens: torch.Tensor = None,
    num_computed_tokens: torch.Tensor = None,
    block_idx_first_scheduled_token: torch.Tensor = None,
    block_idx_last_scheduled_token: torch.Tensor = None,
    initial_state_idx: torch.Tensor = None,
    activation: str = None,
    pad_slot_id: int = -1,
    run_mode: int = 0,
    max_query_len: int = -1,
    residual_connection: int = 1,
    block_size: int = 128,
    conv_mode: int = 1,
    inplace: bool = False,
) -> tuple:
    if x.dim() not in (2, 3):
        raise ValueError("x must be 2D (tokens, dim) or 3D (batch, seq, dim)")
    if weight.dim() != 2 or conv_states.dim() != 3:
        raise ValueError("weight must be [width,dim] and conv_states [slots,state,dim]")
    x3d = x.dim() == 3
    if x3d:
        B, S, D = x.shape
        total_tokens = B * S
        if query_start_loc is not None and int(query_start_loc.shape[0]) != B + 1:
            raise ValueError("query_start_loc must have batch+1 entries")
    else:
        total_tokens, D = x.shape
        B = int(query_start_loc.shape[0]) - 1 if query_start_loc is not None else 1
        S = 0
    width = int(weight.shape[0])
    if int(weight.shape[1]) != D or int(conv_states.shape[2]) != D:
        raise ValueError("weight/conv_states channel dim must match x")
    state_len = int(conv_states.shape[1])
    if state_len < width - 1:
        raise ValueError("conv_states state length must be >= width-1")

    act = False
    if activation is not None and activation.lower() not in ("none", ""):
        if activation.lower() in ("silu", "swish"):
            act = True
        else:
            raise NotImplementedError(f"activation {activation} not supported")

    if not x3d and query_start_loc is None:
        raise ValueError("2D x requires query_start_loc")
    has_computed = num_computed_tokens is not None
    if conv_mode == 1 and not has_computed:
        raise ValueError("conv_mode=1 requires num_computed_tokens")
    has_apc = block_idx_last_scheduled_token is not None
    if has_apc:
        if cache_indices is None or cache_indices.dim() != 2:
            raise ValueError("APC mode requires a 2D cache_indices")
        if block_idx_first_scheduled_token is None or initial_state_idx is None:
            raise ValueError("APC mode requires first-block and initial-state indices")
        if not has_computed:
            raise ValueError("APC mode requires num_computed_tokens")

    out = torch.empty(x.shape, dtype=x.dtype, device=x.device)
    if total_tokens == 0:
        return (x if inplace else out), conv_states
    _zero_kernel[(triton.cdiv(total_tokens * D, 256),)](out, total_tokens * D, BLOCK=256)

    qsl = query_start_loc if query_start_loc is not None else x
    cache = cache_indices if cache_indices is not None else x
    accepted = num_accepted_tokens if num_accepted_tokens is not None else x
    computed = num_computed_tokens if num_computed_tokens is not None else x
    first = block_idx_first_scheduled_token if block_idx_first_scheduled_token is not None else x
    last = block_idx_last_scheduled_token if block_idx_last_scheduled_token is not None else x
    init = initial_state_idx if initial_state_idx is not None else x

    ntt = triton.cdiv(total_tokens, _BT)
    ndt = triton.cdiv(D, _BD)
    cache_s0 = cache_indices.stride(0) if cache_indices is not None else 0
    cache_s1 = cache_indices.stride(1) if (cache_indices is not None and cache_indices.dim() == 2) else 0
    cs0, cs1, cs2 = conv_states.stride()
    ws0, ws1 = weight.stride()
    x0, x1, x2 = x.stride(0), (x.stride(1) if x3d else 0), x.stride(-1)
    y0, y1, y2 = out.stride(0), (out.stride(1) if x3d else 0), out.stride(-1)
    common = dict(
        X3D=x3d,
        HAS_QSL=query_start_loc is not None,
        HAS_CACHE=cache_indices is not None,
        HAS_ACCEPT=num_accepted_tokens is not None,
        HAS_COMPUTED=has_computed,
        HAS_APC=has_apc,
    )

    _conv_kernel[(B, ntt, ndt)](
        x, weight, conv_states, qsl, cache, accepted, computed, first, last, init, out,
        B, D, S, state_len, total_tokens, int(pad_slot_id),
        x0, x1, x2, cs0, cs1, cs2, cache_s0, cache_s1, ws0, ws1, y0, y1, y2,
        PAD_ID=int(pad_slot_id),
        BSIZE=int(block_size),
        WIDTH=width,
        CONV_MODE=int(conv_mode),
        RESIDUAL=bool(residual_connection),
        ACT_SILU=act,
        KIND=float_kind(x.dtype),
        BT=_BT,
        BD=_BD,
        **common,
    )

    _cache_write_kernel[(B, ndt)](
        conv_states, x, qsl, cache, accepted, computed, last, init,
        B, D, S, state_len, total_tokens, int(pad_slot_id),
        x0, x1, x2, cs0, cs1, cs2, cache_s0, cache_s1,
        PAD_ID=int(pad_slot_id),
        WIDTH=width,
        STATE_LEN=state_len,
        CKIND=float_kind(conv_states.dtype),
        BD=_BD,
        **common,
    )

    if has_apc:
        _apc_write_kernel[(B, ndt)](
            conv_states, x, qsl, cache, accepted, computed, first, last, init,
            B, D, S, state_len, total_tokens,
            x0, x1, x2, cs0, cs1, cs2, cache_s0, cache_s1,
            PAD_ID=int(pad_slot_id),
            BSIZE=int(block_size),
            WIDTH=width,
            X3D=x3d,
            HAS_QSL=query_start_loc is not None,
            HAS_ACCEPT=num_accepted_tokens is not None,
            HAS_COMPUTED=has_computed,
            MAX_CHUNKS=triton.cdiv(total_tokens, int(block_size)) + 2,
            CKIND=float_kind(conv_states.dtype),
            BD=_BD,
        )

    if inplace:
        _copy_inplace_kernel[(B, ntt, ndt)](
            out, x, qsl, cache, init,
            B, D, S, total_tokens, x0, x1, x2, cache_s0, cache_s1,
            PAD_ID=int(pad_slot_id),
            X3D=x3d,
            HAS_QSL=query_start_loc is not None,
            HAS_CACHE=cache_indices is not None,
            HAS_APC=has_apc,
            BT=_BT,
            BD=_BD,
        )
        return x, conv_states
    return out, conv_states
