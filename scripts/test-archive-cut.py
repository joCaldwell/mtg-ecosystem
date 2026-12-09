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
            commit = '1' * 40
            test_args = ['sh', 'scripts/engine-env.sh', 'node', '--test',
                         'packages/oracle-parser/test/printed-capture.test.ts']
            failure = CompletedProcess(test_args, 1, 'test failure', '')
            with patch.object(cut, 'git', side_effect=['', commit]), \
                    patch.object(cut.subprocess, 'run', return_value=failure) as run:
                with self.assertRaisesRegex(ValueError, 'printed producer tests failed'):
                    cut.build(args)
                run.assert_called_once_with(test_args, cwd=cut.ROOT, capture_output=True, text=True, check=False)
                self.assertFalse(out.exists())

            writer = CompletedProcess([], 0, json.dumps({
                'registryEntry': {'file_sha256': '2' * 64}, 'd0': {'status': 'passed'},
            }), '')
            with patch.object(cut, 'git', side_effect=['', commit, commit, '', commit, '']), \
                    patch.object(cut.subprocess, 'run', side_effect=[CompletedProcess(test_args, 0, '', ''), writer]) as run:
                self.assertEqual(cut.build(args)['producer_revision'], commit)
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

    def test_register_refuses_an_archive_that_differs_from_its_receipt(self):
        with TemporaryDirectory() as tmp:
            archive = Path(tmp) / 'oracle-ast-new.jsonl'
            archive.write_bytes(b'{"cut":"r7"}\n')
            entry = {'manifest_sha256': cut.sha(b'{"cut":"r7"}'), 'file_sha256': 'f' * 64, 'parser_revision': ''}
            verified = {'status': 'candidate', 'd0': {'status': 'passed'}, 'registryEntry': entry,
                        'changedRows': []}
            receipt = {**verified, 'registryEntry': {**entry, 'file_sha256': 'e' * 64},
                       'producerRevision': '1' * 40}
            with patch.object(cut.subprocess, 'run', side_effect=lambda *a, **k: CompletedProcess([], 0, json.dumps(verified), '')):
                with self.assertRaisesRegex(ValueError, 'differs from its build receipt'):
                    cut.verify_d0(archive, receipt)
                receipt['registryEntry'] = entry
                self.assertEqual(cut.verify_d0(archive, receipt)[0]['parser_revision'], '1' * 40)
                receipt['changedRows'] = [{'sourceIndex': 1}]
                with self.assertRaisesRegex(ValueError, 'differs from its build receipt'):
                    cut.verify_d0(archive, receipt)
                verified['d0']['status'] = 'failed'
                with self.assertRaisesRegex(ValueError, 'D0 did not pass'):
                    cut.verify_d0(archive, receipt)

    def test_compile_inputs_pin_the_new_cut_on_the_current_manifest(self):
        baseline = cut.current_inputs()['archive']
        header = {'corpus': {'snapshotFile': 'o.json', 'bytes': 1, 'sha256': '1' * 64},
                  'paperEvidence': {'snapshotFile': 'p.json', 'bytes': 2, 'sha256': '2' * 64},
                  'scope': 's', 'rules': {'edition': 'e', 'sha256': '3' * 64, 'path': 'x'}, 'schemaVersion': 5,
                  'printed': {'k': 1}, 'nameCatalog': {'n': 2},
                  'baseline': {'cut': 'r7', 'fileSha256': baseline['sha256'],
                               'manifestSha256': baseline['headerSha256']}}
        entry = {**ENTRY, 'manifest_file': 'm.json', 'parser_revision': '4' * 40, 'parser_source_sha256': '5' * 64,
                 'r6': {'canonical_records_sha256': '6' * 64, 'file_bytes': 9}}
        pins = {'o.json': cut.inputs.Pin('1' * 64, 1, None), 'p.json': cut.inputs.Pin('2' * 64, 2, None),
                'rules-e.txt': cut.inputs.Pin('3' * 64, 3, None)}
        with patch.object(cut.inputs, 'locked_inputs', return_value={'o.json': pins['o.json']}):
            with self.assertRaisesRegex(ValueError, 'not a locked input'):
                cut.compile_inputs(entry, header, 'oracle-ast-new.jsonl')
        locked = patch.object(cut.inputs, 'locked_inputs', return_value=pins)
        locked.start()
        self.addCleanup(locked.stop)
        manifest = cut.compile_inputs(entry, header, 'oracle-ast-new.jsonl')
        self.assertEqual(manifest['archive'], {'file': 'oracle-ast-new.jsonl', 'schemaVersion': 5, 'bytes': 9,
                                               'sha256': ENTRY['file_sha256'], 'headerSha256': ENTRY['manifest_sha256']})
        self.assertEqual(Path(manifest['oracle']['path']).name, 'o.json')
        self.assertNotIn('legacyArchive', manifest['r6'])
        self.assertEqual((manifest['r6']['legacyRows'], manifest['rules']), ('changed', {'edition': 'e', 'sha256': '3' * 64}))
        self.assertEqual(Path(manifest['r6']['rulesPath']).name, 'rules-e.txt')

        header['baseline']['fileSha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'baseline'):
            cut.compile_inputs(entry, header, 'oracle-ast-new.jsonl')

if __name__ == '__main__':
    unittest.main()
