#!/usr/bin/env python3
"""Self-tests for review_diff.py: mechanic-named variants, KIR and SDK lists, merge base."""
import copy
from pathlib import Path
import subprocess
import tempfile
import unittest

import review_diff as rd


def counts(mechanic=None, groups=None):
    """A minimal scan receipt with KIR variants and mechanic-named groups."""
    groups = groups or {'Node': ['Seq', 'Choose'], 'Amount': ['Fixed'], 'StaticRule': ['Block']}
    mechanic = mechanic or {}
    return {
        'kir_variants': {enum: sorted(members) for enum, members in groups.items()},
        'mechanic_named': {group: list(mechanic.get(group, ())) for group in groups.keys() | mechanic.keys()},
    }


class MechanicNamedTests(unittest.TestCase):
    def test_new_mechanic_named_variant_fails_while_existing_passes(self):
        base = counts({'StaticRule': ['CastAsThoughFlash']})
        self.assertEqual(rd.compare_mechanic_named(base, base), [])
        head = counts({'StaticRule': ['CastAsThoughFlash'], 'Verb': ['Regenerate']})
        self.assertEqual(
            rd.compare_mechanic_named(base, head),
            ['mechanic_named_variants.Verb: base 0 -> head 1\n    + Regenerate'],
        )

    def test_scan_tree_finds_kir_variants_and_mechanic_named_variants(self):
        with tempfile.TemporaryDirectory() as scratch:
            crates = Path(scratch)
            (crates / 'contracts/src/kir').mkdir(parents=True)
            (crates / 'compiler/src').mkdir(parents=True)
            (crates / 'contracts/src/keywords.rs').write_text('pub enum KeywordAbility { Flash, Flying }\n')
            (crates / 'contracts/src/kir/verbs.rs').write_text('pub enum Verb { Draw, Regenerate }\n')
            (crates / 'compiler/src/lib.rs').write_text('fn f() { let _ = Verb::Draw; }\n')
            scanned = rd.scan_tree(crates)
            self.assertEqual(scanned['kir_variants'], {'Verb': ['Draw', 'Regenerate']})
            self.assertEqual(scanned['mechanic_named']['Verb'], ['Regenerate'])

class ListingTests(unittest.TestCase):
    def test_kir_variants_added_and_removed(self):
        # (enum, head variants, expected (added, removed)); the base is counts().
        for enum, members, expected in [
            ('Node', ['Choose', 'Repeat'], (['Node::Repeat'], ['Node::Seq'])),
            # An enum outside the guardrail rows, absent from base: #893's SetExpr::LinkedExile.
            ('SetExpr', ['LinkedExile'], (['SetExpr::LinkedExile'], [])),
        ]:
            with self.subTest(enum):
                head = copy.deepcopy(counts())
                head['kir_variants'][enum] = members
                self.assertEqual(rd.kir_variant_changes(counts(), head), expected)

    def test_sdk_names_cover_types_fields_and_tags(self):
        def export(extra_tag=None, field='amount'):
            tags = [{'type': 'object', 'properties': {'kind': {'const': 'fixed'}, field: {'type': 'integer'}}}]
            if extra_tag:
                tags.append({'type': 'object', 'properties': {'kind': {'const': extra_tag}}})
            return {'schema': {'$schema': 'http://json-schema.org/draft-07/schema#', 'protocol_version': 2, 'routes': [],
                               'roots': {'command': {'$ref': '#/$defs/CommandEnvelope'}},
                               '$defs': {'CommandEnvelope': {'properties': {'verb': {'$ref': '#/$defs/Amount'}}},
                                         'Amount': {'oneOf': tags}}},
                    'bootstrap': {'properties': {'seat': {'enum': ['a', 'b']}}}}
        names = rd.sdk_names(export(), {})
        self.assertLessEqual({'root:command', 'root:command.verb', 'CommandEnvelope', 'Amount', 'Amount.kind', 'Amount.kind=fixed',
                              'Amount.amount', 'root:bootstrap.seat=a', 'root:presentation'}, names)
        new = rd.sdk_names(export('var', field='value'), {})
        self.assertEqual((sorted(new - names), sorted(names - new)),
                         (['Amount.kind=var', 'Amount.value'], ['Amount.amount']))

class MergeBaseTests(unittest.TestCase):
    def test_missing_origin_main_or_merge_base_fails_with_the_fix(self):
        with tempfile.TemporaryDirectory() as scratch:
            repo = Path(scratch)
            def run(*args):
                subprocess.run(['git', '-C', str(repo), '-c', 'user.name=t', '-c', 'user.email=t@t',
                                '-c', 'commit.gpgsign=false', *args], check=True, capture_output=True)
            run('init', '-q', '-b', 'work')
            run('commit', '-q', '--allow-empty', '-m', 'one')
            with self.assertRaisesRegex(rd.Failure, 'origin/main is missing; run `git fetch origin main`'):
                rd.merge_base(repo)
            run('checkout', '-q', '--orphan', 'other')
            run('commit', '-q', '--allow-empty', '-m', 'unrelated')
            run('update-ref', 'refs/remotes/origin/main', 'other')
            run('checkout', '-q', 'work')
            with self.assertRaisesRegex(rd.Failure, 'no merge base with origin/main'):
                rd.merge_base(repo)
            run('update-ref', 'refs/remotes/origin/main', 'work')
            self.assertRegex(rd.merge_base(repo), r'^[0-9a-f]{40}$')
            schema_dir = repo / 'packages/game-server/sdk/schema'
            schema_dir.mkdir(parents=True)
            (schema_dir / 'protocol.schema.json').write_text('{"protocol_version":2}\n')
            (schema_dir / 'bootstrap.schema.json').write_text('{"properties":{}}\n')
            run('add', '.')
            run('commit', '-q', '-m', 'schemas')
            self.assertEqual(rd.tracked_export('HEAD', cwd=repo), {'schema': {'protocol_version': 2}, 'bootstrap': {'properties': {}}})
            # --cached reads tracked snapshots directly, ignoring any stale mtg-server and never writing sdk-schema-exports.
            self.assertEqual(rd.worktree_tracked_export(cwd=repo), {'schema': {'protocol_version': 2}, 'bootstrap': {'properties': {}}})
            cache = rd.sdk_cache(cwd=repo)
            self.assertFalse(cache.exists())
            orig_root, orig_git = rd.ROOT, rd.git
            try:
                rd.ROOT = repo
                rd.git = lambda *a, cwd=repo, check=True: orig_git(*a, cwd=repo, check=check)
                (repo / 'packages/game-server/tools').mkdir(parents=True)
                (repo / 'packages/game-server/tools/presentation.schema.json').write_text('{}\n')
                self.assertEqual(rd.sdk_changes('HEAD', Path('/nonexistent/stale-mtg-server'),
                                                head_export=rd.worktree_tracked_export(cwd=repo), persist=False), ([], []))
                self.assertFalse(cache.exists())
            finally:
                rd.ROOT, rd.git = orig_root, orig_git


if __name__ == '__main__':
    unittest.main()
