#!/usr/bin/env python3
"""Self-tests for review_diff.py: the guardrail fail rule, accepted variants, KIR and SDK lists."""
import copy
from pathlib import Path
import subprocess
import tempfile
import unittest

import review_diff as rd


def counts(single=None, closed=0, closed_names=(), groups=None):
    """A minimal guardrail receipt with one plain row, one grouped row and the single-producer row."""
    groups = groups or {'Node': ['Seq', 'Choose'], 'Amount': ['Fixed'], 'StaticRule': ['Block']}
    single = dict(single or {})
    return {
        'source_sha256': 'x',
        'kir_variants': {enum: sorted(members) for enum, members in groups.items()},
        'closed_kir_vocabulary': {'count': closed, 'names': list(closed_names)},
        'binder_fields': {'count': 0, 'fields': []},
        'mechanic_named_variants': {
            group: {'count': 0, 'names': [], 'all_variants': sorted(members)} for group, members in groups.items()},
        'single_producer_kir_variants': {'count': len(single), 'sites': single},
    }


class GuardrailTests(unittest.TestCase):
    def test_a_risen_row_fails_with_its_counts_and_new_sites(self):
        failures, compared = rd.compare_guardrails(counts(), counts(closed=1, closed_names=['a.rs:Verb::Foo']), {})
        self.assertEqual(compared, 6)
        self.assertEqual(failures, ['closed_kir_vocabulary: base 0 -> head 1\n    + a.rs:Verb::Foo'])

    def test_a_row_without_a_count_is_an_error_not_a_skip(self):
        head = counts()
        head['new_row'] = {'names': []}
        with self.assertRaises(rd.Failure):
            rd.compare_guardrails(counts(), head, {})

    def test_single_producer_rise_passes_only_for_accepted_variants(self):
        base = counts({'Amount::Half': 'c.rs:1'})
        accepted = {'Node::Repeat': 'CAP-10'}
        head = counts({'Amount::Half': 'c.rs:1', 'Node::Repeat': 'c.rs:9'})
        self.assertEqual(rd.compare_guardrails(base, head, accepted)[0], [])
        head = counts({'Amount::Half': 'c.rs:1', 'Node::Repeat': 'c.rs:9', 'Node::Other': 'c.rs:12'})
        self.assertEqual(rd.compare_guardrails(base, head, accepted)[0],
                         ['single_producer_kir_variants: base 1 -> head 2\n    + Node::Other: c.rs:12'])


class AcceptedTests(unittest.TestCase):
    def check(self, base, head):
        return rd.check_accepted({'Node::Repeat': 'CAP-10'}, base, head)

    def test_pending_entry_passes_and_prints_its_item(self):
        failures, lines = self.check(counts(), counts())
        self.assertEqual((failures, lines), ([], ['  Node::Repeat (CAP-10): pending, not declared yet']))

    def test_entry_whose_variant_was_removed_fails(self):
        groups = {'Node': ['Seq', 'Choose', 'Repeat'], 'Amount': ['Fixed'], 'StaticRule': ['Block']}
        failures, _ = self.check(counts({'Node::Repeat': 'c.rs:9'}, groups=groups), counts())
        self.assertEqual(len(failures), 1)
        self.assertIn('was removed at head', failures[0])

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
