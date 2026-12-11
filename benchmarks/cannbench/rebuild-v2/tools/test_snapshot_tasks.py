"""Regression checks for public API responses that mix multiple task contracts."""
import copy
import unittest
from unittest.mock import patch
import http.client
import snapshot_tasks as snapshot


def response():
    return {
        'operator': {'name': 'Example', 'schema': 'example(Tensor x) -> Tensor'},
        'golden_source': 'def example(x):\n    return x\n',
        'cases': [{'operator': 'Example', 'case_id': index} for index in range(1, 21)]
                 + [{'operator': 'Exp', 'case_id': 1}],
        'multi_operators': [{'operator': 'Example', 'desc_md': '# Example\n\nexample(x)'}],
        'api_description_md': '# Exp\n\nexp(x)',
    }


class ContractSelectionTest(unittest.TestCase):
    def test_selects_matching_description_and_cases(self):
        _, _, cases, description, source = snapshot.select_task(response(), 'Example', 'example')
        self.assertEqual(len(cases), 20)
        self.assertEqual(description, '# Example\n\nexample(x)')
        self.assertEqual(source, 'matching-multi-operator-desc-md')

    def test_wrong_markdown_uses_labeled_schema_fallback(self):
        data = response()
        data['multi_operators'][0]['desc_md'] = '# Exp\n\nexp(x)'
        *_, description, source = snapshot.select_task(data, 'Example', 'example')
        self.assertIn('example(Tensor x)', description)
        self.assertEqual(source, 'generated-from-validated-schema')

    def test_rejects_other_operator_schema_golden_and_duplicate_cases(self):
        mutations = [
            lambda data: data['operator'].update(name='Exp'),
            lambda data: data['operator'].update(schema='exp(Tensor x) -> Tensor'),
            lambda data: data.update(golden_source='def exp(x):\n    return x\n'),
            lambda data: data['cases'][0].update(case_id=2),
        ]
        for mutate in mutations:
            with self.subTest(mutation=mutate):
                data = copy.deepcopy(response())
                mutate(data)
                with self.assertRaises(ValueError):
                    snapshot.select_task(data, 'Example', 'example')

    def test_incomplete_transfer_retries_and_remains_bounded(self):
        with patch.object(snapshot.urllib.request, 'urlopen', side_effect=http.client.IncompleteRead(b'', 1)) as fetch:
            with patch.object(snapshot.time, 'sleep') as sleep:
                with self.assertRaises(http.client.IncompleteRead):
                    snapshot.get_json('/public-fixture')
        self.assertEqual(fetch.call_count, 5)
        self.assertEqual([call.args[0] for call in sleep.call_args_list], [1, 2, 4, 8])


if __name__ == '__main__':
    unittest.main()
