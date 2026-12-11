"""Verify the checked-in public contract inventory without network access."""
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def verify(root=ROOT):
    manifest = json.loads((root / 'task-manifest.json').read_text())
    operators = manifest['operators']
    assert manifest['operator_count'] == len(operators) == 60, 'operator count'
    assert len({item['operator'] for item in operators}) == 60, 'duplicate operator'
    assert len({item['function_name'] for item in operators}) == 60, 'duplicate function'
    assert manifest['public_case_count'] == sum(item['cases'] for item in operators) == 1200
    for item in operators:
        directory = (root / item['directory']).resolve()
        assert directory.is_relative_to(root.resolve()), 'invalid task directory'
        assert set(item['sha256']) == {'operator.json', 'cases.json', 'golden.py', 'README.md'}
        for filename, expected in item['sha256'].items():
            assert hashlib.sha256((directory / filename).read_bytes()).hexdigest() == expected, str(directory / filename)
        cases = json.loads((directory / 'cases.json').read_text())
        assert len(cases) == item['cases'] == 20
        assert {case['case_id'] for case in cases} == set(range(1, 21))
        assert all(case['operator'] == item['operator'] for case in cases)
    print('Verified: 60 operators, 1200 public cases, 240 SHA-256 file digests')


if __name__ == '__main__':
    verify()
