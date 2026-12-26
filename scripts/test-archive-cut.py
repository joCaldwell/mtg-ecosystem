import argparse
import importlib.util
import json
from pathlib import Path
from subprocess import CompletedProcess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location('archive_cut', Path(__file__).with_name('archive-cut.py'))
cut = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cut)
LOCK = '{\n  "schemaVersion": 1,\n  "inputs": {\n    "a.json": {\n      "sha256": "aa",\n      "bytes": 1\n    }\n  },\n  "collections": {}\n}\n'
ENTRY = {'file_sha256': 'b' * 64, 'manifest_sha256': 'c' * 64, 'r6': {'file_bytes': 7}}


class ArchiveCut(unittest.TestCase):
    def test_build_runs_printed_producer_tests_before_the_writer(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / 'output'
            args = argparse.Namespace(name='r7-test', out=out, oracle=None, paper_evidence=None)
            test_args = ['sh', 'scripts/engine-env.sh', 'node', '--test',
                         'packages/oracle-parser/test/printed-capture.test.ts']
            failure = CompletedProcess(test_args, 1, 'test failure', '')
            with patch.object(cut.subprocess, 'run', return_value=failure) as run:
                with self.assertRaisesRegex(ValueError, 'printed producer tests failed'):
                    cut.build(args)
                run.assert_called_once_with(test_args, cwd=cut.ROOT, capture_output=True, text=True, check=False)
                self.assertFalse(out.exists())

            writer = CompletedProcess([], 0, json.dumps({'registryEntry': ENTRY}), '')
            with patch.object(cut.subprocess, 'run', side_effect=[CompletedProcess(test_args, 0, '', ''), writer]) as run:
                built = cut.build(args)
                self.assertEqual(built['sha256'], ENTRY['file_sha256'])
                self.assertEqual([call.args[0] for call in run.call_args_list], [
                    test_args,
                    ['sh', 'scripts/engine-env.sh', 'node', '--max-old-space-size=8192', 'scripts/archive-parser.ts',
                     '--output', str(out / 'oracle-ast-r7-test.jsonl')],
                ])

    def test_lock_entry_replaces_only_the_predecessor(self):
        lock = json.loads(LOCK)
        lock['inputs']['oracle-ast-old.jsonl'] = ENTRY
        result = cut.replace_lock_entry(lock, 'oracle-ast-old.jsonl', 'oracle-ast-new.jsonl', ENTRY, '2026-11-01')
        self.assertNotIn('oracle-ast-old.jsonl', result['inputs'])
        self.assertEqual(result['inputs']['a.json'], json.loads(LOCK)['inputs']['a.json'])
        value = result['inputs']['oracle-ast-new.jsonl']
        self.assertEqual((value['sha256'], value['bytes']), (ENTRY['file_sha256'], 7))
        self.assertEqual(value['captured'], '2026-11-01')
        self.assertIn(ENTRY['manifest_sha256'], value['origin'])
        with self.assertRaises(ValueError):
            cut.replace_lock_entry(lock, 'absent.jsonl', 'one.jsonl', ENTRY, '2026-11-01')


if __name__ == '__main__':
    unittest.main()
