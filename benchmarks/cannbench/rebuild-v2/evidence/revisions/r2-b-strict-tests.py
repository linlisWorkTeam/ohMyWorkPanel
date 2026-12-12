import importlib
import importlib.util
from pathlib import Path

import pytest
import torch


TASKS = Path(__file__).resolve().parents[1] / 'tasks'


def check(name, args, kwargs=None, *, equal_nan=False):
    kwargs = kwargs or {}
    path, = TASKS.glob(f'*/{name}/golden.py')
    spec = importlib.util.spec_from_file_location(f'r2_b_golden_{name}', path)
    golden = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(golden)
    expected = getattr(golden, name)(*args, **kwargs)
    candidate = getattr(importlib.import_module(f'cann_bench.{name}'), name)
    actual = candidate(*args, **kwargs)
    if name == 'flash_attention_score_grad_enhance':
        # The CPU oracle returns FP64; the schema requires input-dtype gradients.
        expected = tuple(g.to(x.dtype) for g, x in zip(expected, args))
    torch.testing.assert_close(actual, expected, rtol=3e-5, atol=3e-6, equal_nan=equal_nan)
    return actual


@pytest.fixture
def rand():
    gen = torch.Generator().manual_seed(7)

    def random(*shape):
        return torch.randn(shape, generator=gen) * 0.2

    return random


@pytest.mark.parametrize('layout,mode', [(0, 'half'), (1, 'interleaved')])
def test_apply_rotary_pos_emb(rand, layout, mode):
    q, k = rand(1, 3, 4, 2).transpose(-1, -2), rand(1, 3, 1, 4)
    if layout:
        q, k = q.transpose(1, 2), k.transpose(1, 2)
    cos = rand(3, 2)
    cos[0, 0] = float('nan')
    check('apply_rotary_pos_emb', (q, k, cos, rand(3, 2)),
          {'layout': layout, 'rotaryMode': mode}, equal_nan=True)


def test_kv_cache_append(rand):
    k, v = rand(2, 2, 2, 3).transpose(-1, -2), rand(2, 2, 3, 2)
    before = k.clone(), v.clone()
    new_k, new_v = rand(3, 3, 2), rand(3, 3, 2)
    args = (k, v, new_k, new_v, torch.tensor([3, 0, 3]))
    actual = check('kv_cache_append', args)
    assert actual[0].stride() == k.stride()
    assert actual[0] is k and actual[1] is v
    torch.testing.assert_close(k[1, 0], before[0][1, 0])
    torch.testing.assert_close(v[0, 1], before[1][0, 1])
    after = k.clone(), v.clone()
    from cann_bench.kv_cache_append import kv_cache_append
    with pytest.raises(ValueError):
        kv_cache_append(*args[:-1], torch.tensor([0, 1, 4]))
    torch.testing.assert_close((k, v), after)


def test_attention_residual(rand):
    check('attention_residual', (rand(3, 1, 2, 4), rand(1, 2, 4),
                                rand(4), rand(4), 0.4))


def test_gqa(rand):
    check('gqa', (rand(1, 2, 4, 4), rand(1, 3, 2, 4), rand(1, 3, 2, 4)),
          {'is_causal': True})


def test_mla(rand):
    q, qr, k, kr = rand(1, 4, 2, 3), rand(1, 4, 2, 2), rand(1, 2, 3, 3), rand(1, 2, 3, 2)
    check('mla', (q, qr, k, kr, k),
          {'numKVHeads': 2, 'inputLayout': 'BNSD', 'is_causal': True})


def test_selective_scan(rand):
    check('selective_scan', (rand(1, 3, 2), rand(1, 3, 2).abs(), -rand(2, 3).abs(),
                             rand(1, 3, 3), rand(1, 3, 3), rand(2), rand(1, 3, 2)))


def test_sparse_flash_attention(rand):
    q, kv = rand(1, 2, 2, 64), rand(1, 3, 1, 64)
    indices = torch.tensor([[[[2]], [[1]]]], dtype=torch.int32)
    got = check('sparse_flash_attention', (q, kv, kv, indices, 0.125), {'is_causal': True})
    assert torch.count_nonzero(got[:, 0]) == 0


def test_compressed_sparse_attention_core(rand):
    check('compressed_sparse_attention_core',
          (rand(1, 3, 2, 4), rand(1, 1, 4), rand(1, 4, 4),
           torch.tensor([[[0, -1], [0, -1], [0, -1]]]), rand(2)), {'query_start': 1})


def test_kimi_delta_attention(rand):
    check('kimi_delta_attention',
          (rand(1, 3, 2, 3), rand(1, 3, 2, 3), rand(1, 3, 2, 2),
           -rand(1, 3, 2, 3).abs(), rand(1, 3, 2).abs(), rand(1, 2, 3, 2)))


def test_mla_prolog(rand):
    check('mla_prolog', (rand(1, 2, 5), rand(5, 3), rand(3, 12), rand(2, 2, 3),
                         rand(5, 7), rand(3), rand(3), rand(1, 2, 4), rand(1, 2, 4), 2))


def test_lstm(rand):
    wi = [rand(12, 2) for _ in range(4)]
    wh = [rand(12, 1) for _ in range(4)]
    bi = [rand(12) for _ in range(4)]
    bh = [rand(12) for _ in range(4)]
    wr = [rand(1, 3) for _ in range(4)]
    check('lstm', (rand(1, 3, 2), wi, wh, 2, 3),
          dict(numLayers=2, batchFirst=True, dropout=0.2, bidirectional=True, projSize=1,
               bias_ih=bi, bias_hh=bh, weight_hr=wr, h0=rand(4, 1, 1), c0=rand(4, 1, 3)))


@pytest.mark.parametrize('muon,update_first,dtype', [
    (False, False, torch.float32), (True, True, torch.float32), (True, True, torch.float64),
])
def test_lact_ttt_chunk(rand, muon, update_first, dtype):
    args = (rand(1, 3, 1, 2), rand(1, 3, 1, 2), rand(1, 3, 1, 2),
            rand(1, 1, 3, 2), rand(1, 1, 2, 3), rand(1, 1, 3, 2), rand(1, 3, 1).abs())
    check('lact_ttt_chunk', tuple(x.to(dtype) for x in args),
          dict(chunk_size=2, use_muon=muon, update_first=update_first))


def test_flash_attention_score_grad_enhance(rand):
    q, k, v, dy = rand(3, 2, 3), rand(4, 1, 3), rand(4, 1, 2), rand(3, 2, 2)
    check('flash_attention_score_grad_enhance', (q, k, v, dy, 2),
          dict(pse=rand(2, 2), query_rope=rand(3, 2, 2), key_rope=rand(4, 1, 2),
               actual_seq_qlen=[1, 3], actual_seq_kvlen=[2, 4], sparse_mode=3, scale=0.7))


@pytest.mark.parametrize('deterministic', [True, False])
def test_sparse_lightning_indexer_grad_kl_loss_enhance(rand, deterministic):
    keep = torch.tensor([[[0, 0, 1]], [[0, 1, -1]], [[-1, -1, -1]]])
    q, k = rand(3, 2, 3), rand(3, 1, 3)
    qi, ki = rand(3, 2, 2).abs(), rand(3, 1, 2).abs()
    check('sparse_lightning_indexer_grad_kl_loss_enhance',
          (q, k, qi, ki, rand(3, 2), keep), {'sparse_mode': 3, 'deterministic': deterministic})


def test_flash_attention_score_grad_enhance_bsnd_mask(rand):
    q, k, v, dy = rand(2, 2, 2, 2), rand(2, 3, 1, 2), rand(2, 3, 1, 2), rand(2, 2, 2, 2)
    mask = torch.tensor([[[[0, 1, 0], [1, 1, 1]]], [[[0, 0, 0], [0, 1, 0]]]],
                        dtype=torch.bool)
    check('flash_attention_score_grad_enhance', (q, k, v, dy, 2),
          dict(input_layout='BSND', atten_mask=mask, actual_seq_qlen=[2, 1],
               actual_seq_kvlen=[3, 2], sparse_mode=0))
