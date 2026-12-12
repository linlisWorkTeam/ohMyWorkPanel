"""Static candidate inventory checks; not a numerical or device validation."""
import ast
import hashlib
import json
from pathlib import Path

ALLOWED_TORCH_CALLS = {'empty', 'empty_like', 'empty_strided', 'broadcast_shapes'}
FORBIDDEN_METHODS = {'contiguous', 'copy_', 'clone', 'numpy', 'cpu', 'cuda', 'npu', 'to'}


def audit_module(source, function_name):
    tree = ast.parse(source)
    errors = []
    torch_aliases = {'torch'}
    kernels = set()
    for node in tree.body:
        if isinstance(node, ast.Import):
            for name in node.names:
                if name.name == 'torch' or name.name.startswith('torch.'):
                    torch_aliases.add(name.asname or 'torch')
                if name.name.startswith(('tasks.', 'golden')):
                    errors.append('candidate imports a reference implementation')
        elif isinstance(node, ast.ImportFrom):
            if node.module and node.module.startswith('torch') and not (node.module == 'torch' and all(n.name == 'Tensor' for n in node.names)):
                errors.append('from torch imports must be limited to Tensor annotations')
            if node.module and node.module.startswith(('tasks', 'golden')):
                errors.append('candidate imports a reference implementation')
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            if any(ast.unparse(d).split('(')[0] == 'triton.jit' for d in node.decorator_list):
                kernels.add(node.name)
    ordinary_globals = set()
    for node in tree.body:
        if isinstance(node, (ast.Assign, ast.AnnAssign)) and isinstance(node.value, (ast.Constant, ast.List, ast.Tuple, ast.Dict, ast.Set)):
            targets = node.targets if isinstance(node, ast.Assign) else [node.target]
            ordinary_globals.update(target.id for target in targets if isinstance(target, ast.Name))
    for node in tree.body:
        if isinstance(node, ast.FunctionDef) and node.name in kernels:
            local_names = {a.arg for a in node.args.args + node.args.kwonlyargs}
            local_names.update(n.id for n in ast.walk(node) if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Store))
            referenced = {n.id for n in ast.walk(node) if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Load)}
            for name in sorted((referenced - local_names) & ordinary_globals):
                errors.append('ordinary Python global referenced inside JIT kernel: ' + name)
    functions = {n.name: n for n in tree.body if isinstance(n, ast.FunctionDef)}
    if function_name and function_name not in functions:
        errors.append('missing public function ' + function_name)
    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue
        name = ast.unparse(node.func)
        root = name.split('.')[0]
        if root in torch_aliases and name.split('.', 1)[-1] not in ALLOWED_TORCH_CALLS:
            errors.append('Torch computation or unsupported allocation: ' + name)
        if isinstance(node.func, ast.Attribute) and node.func.attr in FORBIDDEN_METHODS:
            # Triton casts are allowed inside jit kernels; wrappers are checked separately.
            if node.func.attr != 'to':
                errors.append('forbidden tensor/layout method: ' + name)
    for name, function in functions.items():
        if name in kernels:
            continue
        for node in ast.walk(function):
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) and node.func.attr == 'to':
                errors.append('dtype/device conversion outside a kernel: ' + ast.unparse(node.func))
    return sorted(set(errors))


def audit(root, require_all=False):
    root = Path(root)
    manifest = json.loads((root / 'task-manifest.json').read_text())
    package = root / 'cann_bench'
    init = package / '__init__.py'
    exports = {}
    if init.exists():
        for n in ast.parse(init.read_text()).body:
            if isinstance(n, ast.ImportFrom) and n.level == 1:
                for a in n.names:
                    exports[a.asname or a.name] = (n.module, a.name)
    report = {'scope': 'static inventory only; does not prove semantics, execution, or 950DT compatibility', 'implemented': [], 'missing': [], 'errors': [], 'source_sha256': {}}
    for item in manifest['operators']:
        name = item['function_name']
        if name not in exports:
            report['missing'].append(name)
            continue
        module, imported = exports[name]
        if not module or not all(p.isidentifier() for p in module.split('.')):
            report['errors'].append(name + ': invalid module export')
            continue
        path = package.joinpath(*module.split('.')).with_suffix('.py')
        if not path.is_file():
            report['errors'].append(name + ': module not found')
            continue
        source = path.read_text()
        report['errors'].extend(name + ': ' + e for e in audit_module(source, imported))
        candidate = next((n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef) and n.name == imported), None)
        golden = next(n for n in ast.parse((root / item['directory'] / 'golden.py').read_text()).body if isinstance(n, ast.FunctionDef) and n.name == name)
        def parameters(n):
            a = n.args
            return ([x.arg for x in a.posonlyargs], [x.arg for x in a.args], a.vararg.arg if a.vararg else None, [x.arg for x in a.kwonlyargs], a.kwarg.arg if a.kwarg else None, [ast.unparse(x) for x in a.defaults], [ast.unparse(x) if x else None for x in a.kw_defaults])
        if candidate and parameters(candidate) != parameters(golden):
            report['errors'].append(name + ': signature/defaults differ from Golden')
        report['implemented'].append(name)
    for path in sorted(package.rglob('*.py')) if package.exists() else []:
        report['source_sha256'][str(path.relative_to(root))] = hashlib.sha256(path.read_bytes()).hexdigest()
        report['errors'].extend(str(path.relative_to(root)) + ': ' + e for e in audit_module(path.read_text(), None))
    if require_all and report['missing']:
        report['errors'].append('complete package requires all 60 operator exports')
    return report


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--require-all', action='store_true')
    args = parser.parse_args()
    result = audit(args.root, args.require_all)
    print(json.dumps(result, ensure_ascii=False, indent=2))
    raise SystemExit(bool(result['errors']))
