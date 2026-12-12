"""Offline CUDA compiler smoke; does not compile/run on Ascend hardware."""
import hashlib
import importlib
import json
from pathlib import Path
import triton
from triton.backends.compiler import GPUTarget
from triton.compiler import ASTSource

module = importlib.import_module('cann_bench.exp')
source = Path(module.__file__)
report = {'scope': 'Offline CUDA sm80 compilation only; no GPU/NPU execution and no Ascend compilation.', 'triton_version': triton.__version__, 'source_sha256': hashlib.sha256(source.read_bytes()).hexdigest(), 'variants': []}
for dtype, kind in [('fp16', 0), ('bf16', 1), ('fp32', 2)]:
    for use_log in (False, True):
        signature = {'x_ptr': '*' + dtype, 'y_ptr': '*' + dtype, 'n_elements': 'i32', 'dims': ('i32', 'i32'), 'x_strides': ('i32', 'i32'), 'scale': 'fp32', 'shift': 'fp32', 'log_base': 'fp32'}
        variant = {'dtype': dtype, 'use_log': use_log, 'rank': 2, 'block': 128, 'scale_shift': 'runtime fp32', 'enable_fp_fusion': False}
        try:
            compiled = triton.compile(ASTSource(module._exp_kernel, signature=signature, constexprs={'USE_LOG': use_log, 'OUT_KIND': kind, 'BLOCK': 128}), target=GPUTarget('cuda', 80, 32), options={'enable_fp_fusion': False})
            ptx = compiled.asm['ptx']
            variant.update(passed=True, ptx_sha256=hashlib.sha256(ptx.encode()).hexdigest(), ptx_has_fma='fma.rn.f32' in ptx)
        except Exception as exc:
            variant.update(passed=False, error=str(exc))
        report['variants'].append(variant)
print(json.dumps(report, ensure_ascii=False, indent=2))
raise SystemExit(any(not v['passed'] or v.get('ptx_has_fma') for v in report['variants']))
