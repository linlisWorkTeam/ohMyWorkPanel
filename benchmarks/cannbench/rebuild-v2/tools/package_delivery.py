"""Build deterministic, manifest-bound ZIPs from an explicit frozen project."""
import argparse
import hashlib
import json
from pathlib import Path
import zipfile
from audit_candidates import audit


def sha(data):
    return hashlib.sha256(data).hexdigest()


def archive(destination, entries):
    manifest = {name: {'size': len(data), 'sha256': sha(data)} for name, data in sorted(entries.items())}
    if 'FILE_MANIFEST.json' in entries:
        raise ValueError('manifest path is reserved')
    entries = {**entries, 'FILE_MANIFEST.json': (json.dumps(manifest, indent=2) + '\n').encode()}
    with zipfile.ZipFile(destination, 'w', zipfile.ZIP_DEFLATED) as output:
        for name, data in sorted(entries.items()):
            if name.startswith('/') or '..' in Path(name).parts:
                raise ValueError('invalid archive path')
            entry = zipfile.ZipInfo(name, date_time=(2026, 12, 11, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.external_attr = 0o100644 << 16
            output.writestr(entry, data)
    with zipfile.ZipFile(destination) as check:
        assert check.testzip() is None
        for name, record in manifest.items():
            assert sha(check.read(name)) == record['sha256']
    data = destination.read_bytes()
    return {'file': destination.name, 'size': len(data), 'sha256': sha(data), 'files': len(entries)}


def collect(root, directories, filenames):
    result = {}
    for name in filenames:
        path = root / name
        if not path.is_file() or path.is_symlink():
            raise ValueError('required regular file missing: ' + name)
        result[name] = path.read_bytes()
    for directory in directories:
        for path in sorted((root / directory).rglob('*')):
            relative = path.relative_to(root)
            if any(part.startswith('.') or part == '__pycache__' for part in relative.parts):
                continue
            if path.is_symlink():
                raise ValueError('symlink in delivery input')
            if path.is_file() and path.suffix in {'.py', '.json', '.md', '.toml', '.patch', '.png', '.jpg', '.jpeg', '.webp', '.yml', '.sh', '.zip'}:
                result[str(relative)] = path.read_bytes()
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--wheel', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root = args.root.resolve()
    report = audit(root, require_all=True)
    if report['errors']:
        raise SystemExit(json.dumps(report['errors'], ensure_ascii=False))
    validation_path = root / 'evidence/final-local-validation.json'
    validation = json.loads(validation_path.read_text())
    frozen = {str(path.relative_to(root)): sha(path.read_bytes())
              for folder in ['cann_bench', 'tests']
              for path in sorted((root / folder).glob('*.py'))}
    if (validation.get('exit_code') != 0
            or validation.get('source_unchanged_during_run') is not True
            or validation.get('static_audit_exit_code') != 0
            or frozen != validation.get('source_sha256')):
        raise SystemExit('candidate/test inventory differs from successful frozen validation')
    if args.wheel.suffix != '.whl' or not args.wheel.is_file():
        raise SystemExit('built wheel is required')
    with zipfile.ZipFile(args.wheel) as wheel:
        actual = {name for name in wheel.namelist() if name.startswith('cann_bench/') and name.endswith('.py')}
        if actual != set(report['source_sha256']):
            raise SystemExit('wheel candidate inventory differs from frozen project')
        for name, expected in report['source_sha256'].items():
            if sha(wheel.read(name)) != expected:
                raise SystemExit('stale wheel source: ' + name)
    args.output.mkdir(parents=True, exist_ok=True)
    common = ['README.md', 'LICENSE.upstream', 'setup.py', 'pyproject.toml', 'task-manifest.json']
    project = collect(root, ['cann_bench', 'tasks', 'tests', 'tools', 'evidence', 'runtime'], common)
    submission = collect(root, ['cann_bench'], ['README.md', 'LICENSE.upstream', 'setup.py', 'pyproject.toml'])
    submission['dist/' + args.wheel.name] = args.wheel.read_bytes()
    submission['VALIDATION.json'] = json.dumps(report, ensure_ascii=False, indent=2).encode() + b'\n'
    retrospective = collect(root, ['evidence', 'runtime'], ['README.md', 'LICENSE.upstream'])
    outputs = []
    for kind, entries in [('project', project), ('submission', submission), ('retrospective', retrospective)]:
        outputs.append(archive(args.output / f'cannbench-rebuild-v2-{kind}.zip', entries))
    manifest = {'scope': '60 basic candidate implementations; see per-operator evidence for tested/failed/unverified status; no official submission or 950DT claim', 'archives': outputs, 'candidate_sources': report['source_sha256'], 'frozen_validation_sha256': sha(validation_path.read_bytes())}
    (args.output / 'DELIVERY_MANIFEST.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(outputs, indent=2))


if __name__ == '__main__':
    main()
