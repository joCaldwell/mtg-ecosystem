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


def row(oid, name, status='parsed', ast='x', lines=(('Flying', True, 'static'),), printing=None):
    result = {'name': name, 'ok': all(ok for _, ok, _ in lines),
              'lines': [{'text': text, 'ok': ok, **({'ability': {'kind': kind}} if ok else {})} for text, ok, kind in lines]}
    return {'oracleIdentity': oid, 'source': {'id': printing or oid, 'name': name}, 'status': status, 'astSha256': ast,
            'printedSha256': f'p{ast}', 'faces': [{'sourceFaceIndex': 0, 'status': status, 'result': result}]}


def write_archive(path, rows):
    path.write_text('\n'.join(json.dumps(r) for r in [{'cut': 'r7'}, *rows]) + '\n', encoding='utf-8')


class ArchiveCut(unittest.TestCase):
    def test_names_are_kebab_case(self):
        self.assertEqual(cut.archive_name('r7-b3'), 'oracle-ast-r7-b3.jsonl')
        for bad in ('R7', 'r7_b3', '-r7', 'r7/../x'):
            with self.assertRaises(ValueError):
                cut.archive_name(bad)

    def test_build_runs_printed_producer_tests_before_the_writer(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / 'output'
            args = argparse.Namespace(name='r7-test', out=out)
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
                    ['sh', 'scripts/engine-env.sh', 'node', 'scripts/archive-parser.ts',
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

    def test_register_refuses_a_locked_name_before_reading_anything(self):
        locked = next(name for name in json.loads(cut.LOCK.read_bytes())['inputs'] if name.startswith('oracle-ast-r7'))
        args = argparse.Namespace(name=locked.removeprefix('oracle-ast-').removesuffix('.jsonl'), archive=None,
                                  fixture=['00000000-0000-0000-0000-000000000000'], sim=Path('sim'))
        with TemporaryDirectory() as tmp, patch.object(cut, 'BUILDS', Path(tmp)), \
                patch.object(cut.subprocess, 'run') as run, self.assertRaisesRegex(ValueError, 'already locked'):
            cut.register(args)
        run.assert_not_called()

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
        manifest = cut.compile_inputs(entry, header, 'oracle-ast-new.jsonl')
        self.assertEqual(manifest['archive'], {'file': 'oracle-ast-new.jsonl', 'schemaVersion': 5, 'bytes': 9,
                                               'sha256': ENTRY['file_sha256'], 'headerSha256': ENTRY['manifest_sha256']})
        self.assertEqual(Path(manifest['oracle']['path']).name, 'o.json')
        self.assertNotIn('legacyArchive', manifest['r6'])
        self.assertEqual((manifest['r6']['legacyRows'], manifest['rules']), ('changed', {'edition': 'e', 'sha256': '3' * 64}))

        header['baseline']['fileSha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'baseline'):
            cut.compile_inputs(entry, header, 'oracle-ast-new.jsonl')

    def test_report_lists_changed_rows_lines_kinds_and_witnesses(self):
        with TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            old, new = tmp / 'old.jsonl', tmp / 'new.jsonl'
            duplicate = row('c', 'Reworded', 'excluded', None, (), printing='duplicate')
            write_archive(old, [row('a', 'Same'), row('b', 'Fixed', 'unparsed', None, (('Draw a card.', False, None),)),
                                row('c', 'Reworded', ast='1'), row('d', 'Evidence'), duplicate])
            write_archive(new, [row('a', 'Same'), row('b', 'Fixed', lines=(('Draw a card.', True, 'spell'),)),
                                row('c', 'Reworded', ast='2', lines=(('Flying', False, None),)),
                                {**row('d', 'Evidence'), 'printedSha256': 'other'}, duplicate])
            (tmp / 'provenance.json').write_text(json.dumps({'records': [{'oracle_id': 'c'}, {'oracle_id': 'a'}]}))
            with patch.object(cut, 'FIXTURES', tmp):
                result = cut.report(argparse.Namespace(old=str(old), new=str(new), out=tmp / 'out'))
            self.assertEqual((result['changed'], result['newly_parsed_lines'], result['newly_failed_lines'],
                              result['witness_fixtures_changed']), (3, 1, 1, 1))
            self.assertEqual((tmp / 'out/changed-ids.txt').read_text(), 'b\nc\nd\n')
            text = (tmp / 'out/report.md').read_text()
            for line in ('| unparsed -> parsed | 1 | Fixed |', '| parsed, AST changed | 1 | Reworded |',
                         '| parsed, evidence only | 1 | Evidence |', '| spell | 1 | +1 |', '| static | 2 | -1 |', '- c'):
                self.assertIn(line, text)

    def test_registration_rolls_back_if_a_tracked_write_fails(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            staged = root / 'staged'
            staged.mkdir()
            for name, text in [('first', 'new first'), ('second', 'new second'), ('new', 'new file')]:
                (staged / name).write_text(text)
            for name in ('first', 'second', 'old'):
                (root / name).write_text(f'old {name}')
            replace = cut.os.replace

            def fail_second(source, target):
                if source == staged / 'second':
                    raise OSError('injected write failure')
                replace(source, target)

            with patch.object(cut, 'FIXTURES', root), patch.object(cut.os, 'replace', side_effect=fail_second):
                with self.assertRaisesRegex(OSError, 'injected write failure'):
                    cut.install_registration(staged, {root / 'new': staged / 'new', root / 'first': staged / 'first',
                                                      root / 'old': None, root / 'second': staged / 'second'})
            self.assertFalse((root / 'new').exists())
            self.assertEqual((root / 'first').read_text(), 'old first')
            self.assertEqual((root / 'second').read_text(), 'old second')
            self.assertEqual((root / 'old').read_text(), 'old old')


if __name__ == '__main__':
    unittest.main()
