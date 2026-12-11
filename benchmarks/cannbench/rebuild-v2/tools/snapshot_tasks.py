"""Snapshot public task contracts; never execute downloaded Golden code."""
import ast
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import hashlib
import http.client
import json
from pathlib import Path
import re
import urllib.parse
import urllib.request
import urllib.error
import time

ROOT = Path(__file__).resolve().parents[1]
BASE = 'https://cannbench.com'
VERSION = '2.1.1'


def get_json(path):
    for attempt in range(5):
        try:
            with urllib.request.urlopen(BASE + path, timeout=45) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 502, 503, 504) or attempt == 4:
                raise
            retry_after = error.headers.get('Retry-After', '')
            delay = int(retry_after) if retry_after.isdigit() else 2 ** attempt
            if delay > 60:
                raise RuntimeError('Server requested a later retry; preserve completed snapshots') from error
            time.sleep(delay)
        except (urllib.error.URLError, http.client.IncompleteRead, TimeoutError, ConnectionError):
            if attempt == 4:
                raise
            time.sleep(2 ** attempt)


def select_task(benchmark, name, function_name):
    operator = benchmark['operator']
    if operator['name'] != name:
        raise ValueError(f'{name}: response contains {operator["name"]}')
    if not operator['schema'].startswith(function_name + '('):
        raise ValueError(f'{name}: schema function mismatch')
    golden = benchmark['golden_source']
    functions = {node.name for node in ast.parse(golden).body
                 if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))}
    if function_name not in functions:
        raise ValueError(f'{name}: Golden entrypoint missing')
    cases = [case for case in benchmark['cases'] if case['operator'] == name]
    if len(cases) != 20 or {case['case_id'] for case in cases} != set(range(1, 21)):
        raise ValueError(f'{name}: expected public cases 1..20 exactly once')
    entry = next(item for item in benchmark['multi_operators'] if item['operator'] == name)
    # api_description_md can be the default Exp page even for a different operator.
    description = entry.get('desc_md', '')
    title = description.splitlines()[0] if description else ''
    title_ok = re.sub(r'[^a-z0-9]', '', name.lower()) in re.sub(r'[^a-z0-9]', '', title.lower())
    if not title_ok or function_name not in description:
        description = (f'# {name}\n\n'
                       '本说明由本题结构化接口生成；网站 Markdown 未通过题名/入口核验。\n\n'
                       f'{operator.get("description", "")}\n\n'
                       f'```text\n{operator["schema"]}\n```\n\n'
                       '完整参数与类型见 operator.json，公开测例见 cases.json。\n')
        description_source = 'generated-from-validated-schema'
    else:
        description_source = 'matching-multi-operator-desc-md'
    return operator, golden, cases, description, description_source


def snapshot_one(entry):
    name, function = entry['operator'], entry['function_name']
    if not re.fullmatch(r'[a-zA-Z0-9_]+', function):
        raise ValueError('unsafe function name')
    query = urllib.parse.urlencode({'operator': name, 'version': VERSION})
    path = '/api/public/benchmarks/official-tasks?' + query
    benchmark = get_json(path)['benchmark']
    operator, golden, cases, description, description_source = select_task(benchmark, name, function)
    target = ROOT / 'tasks' / entry['level'] / function
    target.mkdir(parents=True, exist_ok=True)
    contents = {
        'operator.json': json.dumps(operator, ensure_ascii=False, indent=2) + '\n',
        'cases.json': json.dumps(cases, ensure_ascii=False, indent=2) + '\n',
        'golden.py': golden,
        'README.md': description,
    }
    hashes = {}
    for filename, content in contents.items():
        data = content.encode('utf-8')
        (target / filename).write_bytes(data)
        hashes[filename] = hashlib.sha256(data).hexdigest()
    return {
        'operator': name, 'function_name': function, 'level': entry['level'],
        'directory': target.relative_to(ROOT).as_posix(), 'source_url': BASE + path,
        'cases': len(cases), 'description_source': description_source, 'sha256': hashes,
    }


def main():
    catalog = get_json('/api/public/catalog?context=leaderboard')
    benchmark = next(item for item in catalog['benchmarks'] if item['slug'] == 'official-tasks')
    entries = benchmark['multi_operators']
    if len(entries) != 60 or len({item['function_name'] for item in entries}) != 60:
        raise ValueError('catalog is not the expected 60 unique operators')
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(snapshot_one, entries))
    results.sort(key=lambda item: (item['level'], item['function_name']))
    manifest = {'benchmark': 'official-tasks', 'version': VERSION,
                'retrieved_at': datetime.now(timezone.utc).isoformat(),
                'operators': results, 'operator_count': len(results),
                'public_case_count': sum(item['cases'] for item in results),
                'scope': 'public contracts only; no hidden cases or candidate solutions'}
    (ROOT / 'task-manifest.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({'operators': len(results), 'public_cases': manifest['public_case_count'],
                      'generated_descriptions': sum(item['description_source'].startswith('generated') for item in results)}))


if __name__ == '__main__':
    main()
