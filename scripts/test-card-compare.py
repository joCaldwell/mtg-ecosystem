#!/usr/bin/env python3
"""Self-tests for scripts/card-compare.py: keying, diff outputs, and new-card pod builder."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('card-compare.py')
spec = importlib.util.spec_from_file_location('card_compare', SCRIPT)
cc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cc)


def make_catalog(defs):
    return {
        'schema_version': 1,
        'rules_edition': 'test',
        'rules_sha256': '0' * 64,
        'definitions': defs,
    }


def make_card(oid, name, *, kind='creature', legendary=False, basic=False, ci=('G',), mv=2, extra=None):
    d = {
        'oracle_id': oid,
        'name': name,
        'characteristics': {
            'basic': basic,
            'color_identity': list(ci),
            'colors': list(ci),
            'kind': kind,
            'legendary': legendary,
            'mana_cost': {'generic': str(mv), 'colored': []},
        },
    }
    if extra is not None:
        d['spell'] = extra
    return d


class CardCompareTests(unittest.TestCase):
    def test_compare_skips_when_compiler_unchanged_and_diffs_gained_lost_changed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / 'repo'
            cache = Path(tmp) / 'cache'
            out = Path(tmp) / 'out'
            root.mkdir()
            (root / 'packages/game-engine/crates/compiler/src').mkdir(parents=True)
            (root / 'packages/game-engine/crates/compiler/src/lib.rs').write_text('pub fn v() -> u32 { 1 }\n')
            archive = Path(tmp) / 'archive.jsonl'
            archive.write_text('{}\n')

            def git(*args):
                subprocess.run(['git', '-C', str(root), '-c', 'user.name=t', '-c', 'user.email=t@t',
                                '-c', 'commit.gpgsign=false', *args], check=True, capture_output=True)

            git('init', '-q', '-b', 'main')
            git('add', '.')
            git('commit', '-q', '-m', 'base')
            base_sha = cc.git('rev-parse', 'HEAD', cwd=root)
            arch_sha = cc.file_sha256(archive)
            ckey = cc.compiler_tree_key(base_sha, arch_sha, cwd=root)

            # Seed base cache directly (simulating shared cache hit).
            base_defs = [
                make_card('id-keep', 'Keep Bear'),
                make_card('id-lose', 'Lost Elf'),
                make_card('id-change', 'Changed Bolt', extra={'a': 1}),
            ]
            base_bulk = Path(tmp) / 'base-bulk'
            base_bulk.mkdir()
            (base_bulk / 'catalog.json').write_text(json.dumps(make_catalog(base_defs)))
            base_cards = cc.index_bulk_catalog(base_bulk)
            entry = cache / f'{ckey}-{arch_sha[:12]}'
            entry.mkdir(parents=True)
            (entry / 'cards-index.json').write_text(json.dumps({
                'version': 2, 'head': base_sha, 'compiler_key': ckey,
                'archive_sha256': arch_sha, 'count': len(base_cards), 'cards': base_cards,
            }))

            old_env = cc.os.environ.get('MTG_CARD_COMPARE_CACHE')
            cc.os.environ['MTG_CARD_COMPARE_CACHE'] = str(cache)
            try:
                # 1. Unchanged compiler tree skips build-ir and reports main_count.
                skipped = cc.compare_head(base_sha, Path('/nonexistent/sim'), out / 'skip', archive=archive, cwd=root)
                self.assertTrue(skipped['skipped'])
                self.assertEqual(skipped['main_count'], 3)
                self.assertEqual((out / 'skip/gained.txt').read_text(), '')

                # 2. Compiler edit triggers fake mtg-catalog build-ir and computes gained/lost/changed.
                (root / 'packages/game-engine/crates/compiler/src/lib.rs').write_text('pub fn v() -> u32 { 2 }\n')
                fake_sim = Path(tmp) / 'mtg-catalog'
                head_defs = [
                    {**make_card('id-keep', 'Keep Bear'), 'provenance': {'archive': 'new-cut'}},
                    make_card('id-gain', 'Gained Dragon'),
                    make_card('id-change', 'Changed Bolt', extra={'a': 2}),
                ]
                fake_sim.write_text(
                    f'#!{sys.executable}\n'
                    'import json, pathlib, sys\n'
                    'out = pathlib.Path(sys.argv[sys.argv.index("--out") + 1])\n'
                    'out.mkdir(parents=True, exist_ok=True)\n'
                    f'(out / "catalog.json").write_text({json.dumps(json.dumps(make_catalog(head_defs)))})\n'
                    'index_rows = [{"oracle_id": "id-lose", "status": "unsupported", "reason_code": "verb:removed_helper"}]\n'
                    '(out / "index.json").write_text(json.dumps({"rows": index_rows}))\n'
                    'print(json.dumps({"manifest_sha256": "deadbeef"}))\n'
                )
                fake_sim.chmod(0o755)
                res = cc.compare_head(base_sha, fake_sim, out / 'diff', archive=archive, cwd=root)
                self.assertFalse(res['skipped'])
                self.assertEqual(res['gained'], [('Gained Dragon', 'id-gain')])
                self.assertEqual(res['lost'], [('Lost Elf', 'id-lose')])
                self.assertEqual(res['lost_by_reason'], [{'reason': 'unsupported: verb:removed_helper', 'count': 1, 'sample': ['Lost Elf']}])
                self.assertEqual(res['changed'], [('Changed Bolt', 'id-change')])
                self.assertEqual((out / 'diff/gained.txt').read_text(), 'Gained Dragon\n')
                self.assertEqual((out / 'diff/lost.txt').read_text(), 'Lost Elf\n')
                self.assertEqual((out / 'diff/changed.txt').read_text(), 'Changed Bolt\tid-change\n')

                # 3. Lost cards stay green (exit 0) and report grouped refusal reasons; a broken comparison still fails.
                cli_ok = subprocess.run([sys.executable, '-B', str(SCRIPT), 'compare', '--base', base_sha,
                                         '--sim', str(fake_sim), '--out', str(out / 'cli-ok'), '--archive', str(archive)],
                                        cwd=root, env={**cc.os.environ, 'MTG_CARD_COMPARE_CACHE': str(cache)}, capture_output=True, text=True)
                self.assertEqual(cli_ok.returncode, 0, cli_ok.stderr)
                parsed = json.loads(cli_ok.stdout)
                self.assertEqual(parsed['lost_count'], 1)
                self.assertEqual(parsed['lost_by_reason'][0]['reason'], 'unsupported: verb:removed_helper')
                cli_err = subprocess.run([sys.executable, '-B', str(SCRIPT), 'compare', '--base', base_sha,
                                          '--sim', str(Path(tmp) / 'missing-sim'), '--out', str(out / 'cli-err'), '--archive', str(archive)],
                                         cwd=root, env={**cc.os.environ, 'MTG_CARD_COMPARE_CACHE': str(cache)}, capture_output=True, text=True)
                self.assertNotEqual(cli_err.returncode, 0)
            finally:
                if old_env is None:
                    cc.os.environ.pop('MTG_CARD_COMPARE_CACHE', None)
                else:
                    cc.os.environ['MTG_CARD_COMPARE_CACHE'] = old_env

    def test_make_new_card_pods_builds_legal_100_card_decks_including_gained(self):
        with tempfile.TemporaryDirectory() as tmp:
            bulk = Path(tmp) / 'bulk'
            bulk.mkdir()
            defs = [
                make_card('b-w', 'Plains', kind='land', basic=True, ci=('W',), mv=0),
                make_card('b-u', 'Island', kind='land', basic=True, ci=('U',), mv=0),
                make_card('b-b', 'Swamp', kind='land', basic=True, ci=('B',), mv=0),
                make_card('b-r', 'Mountain', kind='land', basic=True, ci=('R',), mv=0),
                make_card('b-g', 'Forest', kind='land', basic=True, ci=('G',), mv=0),
                make_card('cmd-wrong', 'Red Boss', kind='creature', legendary=True, ci=('R',), mv=4),
                make_card('cmd-1', 'Gained Hero', kind='creature', legendary=True, ci=('G', 'U'), mv=4),
            ]
            for i in range(40):
                defs.append(make_card(f'cr-{i}', f'Creature {i}', kind='creature', ci=('G',), mv=2))
                defs.append(make_card(f'sp-{i}', f'Spell {i}', kind='sorcery', ci=('U',), mv=2))
            defs.append(make_card('new-spell', 'New Trick', kind='instant', ci=('G',), mv=1))
            (bulk / 'catalog.json').write_text(json.dumps(make_catalog(defs)))
            (bulk / 'index.json').write_text(json.dumps({
                'rows': [{'oracle_id': d['oracle_id'], 'facts': {'legalities': {'commander': 'legal'}}} for d in defs]
            }))
            cmp_file = Path(tmp) / 'compare.json'
            cmp_file.write_text(json.dumps({'gained': [['Gained Hero', 'cmd-1'], ['New Trick', 'new-spell']]}))

            res = cc.make_new_card_pods(bulk, cmp_file, Path(tmp) / 'pods', seat_counts=(2, 4, 6), seed=42)
            self.assertEqual([p['seats'] for p in res['pods']], [2, 4, 6])
            self.assertEqual(res['gained_included'], 2)
            for entry in res['pods']:
                pod = json.loads(Path(entry['file']).read_text())
                self.assertEqual(len(pod['decks']), entry['seats'])
                for deck in pod['decks']:
                    self.assertEqual(sum(row['quantity'] for row in deck), 100)

            # Fault 7: fail when an eligible gained card cannot fit any commander's color identity.
            unfit_defs = [d for d in defs if d['oracle_id'] != 'cmd-1'] + [make_card('new-b', 'Black Spell', kind='sorcery', ci=('B',), mv=2)]
            (bulk / 'catalog.json').write_text(json.dumps(make_catalog(unfit_defs)))
            (bulk / 'index.json').write_text(json.dumps({
                'rows': [{'oracle_id': d['oracle_id'], 'facts': {'legalities': {'commander': 'legal'}}} for d in unfit_defs]
            }))
            cmp_file.write_text(json.dumps({'gained': [['Black Spell', 'new-b']]}))
            with self.assertRaises(cc.CompareError):
                cc.make_new_card_pods(bulk, cmp_file, Path(tmp) / 'pods-fail', seat_counts=(2, 4, 6), seed=42)


if __name__ == '__main__':
    unittest.main()
