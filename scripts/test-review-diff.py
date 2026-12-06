#!/usr/bin/env python3
"""Self-tests for review_diff.py: the guardrail fail rule, accepted variants, KIR and SDK lists."""
import copy
import json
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

    def test_equal_or_lower_rows_pass(self):
        self.assertEqual(rd.compare_guardrails(counts(closed=1), counts(closed=1), {})[0], [])
        self.assertEqual(rd.compare_guardrails(counts(closed=2), counts(closed=1), {})[0], [])

    def test_a_mechanic_named_group_is_its_own_row(self):
        base, head = counts(), counts()
        head['mechanic_named_variants']['StaticRule'].update(count=1, names=['Ward'])
        failures, _ = rd.compare_guardrails(base, head, {})
        self.assertEqual(failures, ['mechanic_named_variants.StaticRule: base 0 -> head 1\n    + Ward'])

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

    def test_pending_entry_declared_single_producer_passes(self):
        groups = {'Node': ['Seq', 'Choose', 'Repeat'], 'Amount': ['Fixed'], 'StaticRule': ['Block']}
        failures, lines = self.check(counts(), counts({'Node::Repeat': 'c.rs:9'}, groups=groups))
        self.assertEqual(failures, [])
        self.assertEqual(lines, ['  Node::Repeat (CAP-10): single-producer at c.rs:9'])

    def test_pending_entry_declared_with_several_producers_fails(self):
        groups = {'Node': ['Seq', 'Choose', 'Repeat'], 'Amount': ['Fixed'], 'StaticRule': ['Block']}
        failures, _ = self.check(counts(), counts(groups=groups))
        self.assertEqual(len(failures), 1)
        self.assertIn('Node::Repeat (CAP-10) is no longer single-producer', failures[0])

    def test_entry_whose_variant_was_removed_fails(self):
        groups = {'Node': ['Seq', 'Choose', 'Repeat'], 'Amount': ['Fixed'], 'StaticRule': ['Block']}
        failures, _ = self.check(counts({'Node::Repeat': 'c.rs:9'}, groups=groups), counts())
        self.assertEqual(len(failures), 1)
        self.assertIn('was removed at head', failures[0])

    def test_malformed_entries_fail(self):
        good = {'variant': 'Node::Repeat', 'item': 'CAP-10'}
        bad = [[{'variant': 'Cell::Repeat', 'item': 'CAP-10'}], [{'variant': 'Node::Repeat', 'item': ''}],
               [{'variant': 'Node::Repeat'}], [good, good], [{**good, 'note': 'x'}], {'oops': 1}]
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / 'accepted.json'
            path.write_text(json.dumps([good]))
            self.assertEqual(rd.load_accepted(path), {'Node::Repeat': 'CAP-10'})
            for listed in bad:
                path.write_text(json.dumps(listed))
                with self.assertRaises(rd.Failure, msg=listed):
                    rd.load_accepted(path)

    def test_the_tracked_list_loads(self):
        self.assertTrue(rd.load_accepted())


class ListingTests(unittest.TestCase):
    def test_kir_variants_added_and_removed(self):
        head = copy.deepcopy(counts())
        head['mechanic_named_variants']['Node']['all_variants'] = ['Choose', 'Repeat']
        self.assertEqual(rd.kir_variant_changes(counts(), head), (['Node::Repeat'], ['Node::Seq']))

    def test_sdk_names_cover_types_fields_and_tags(self):
        def export(extra_tag=None, field='amount'):
            tags = [{'type': 'object', 'properties': {'kind': {'const': 'fixed'}, field: {'type': 'integer'}}}]
            if extra_tag:
                tags.append({'type': 'object', 'properties': {'kind': {'const': extra_tag}}})
            return {'schema': {'protocol_version': 2, 'routes': [],
                               'command': {'properties': {'verb': {'$ref': '#/definitions/Amount'}},
                                           'definitions': {'Amount': {'oneOf': tags}}}},
                    'bootstrap': {'properties': {'seat': {'enum': ['a', 'b']}}}}
        names = rd.sdk_names(export(), {})
        self.assertLessEqual({'root:command', 'root:command.verb', 'Amount', 'Amount.kind', 'Amount.kind=fixed',
                              'Amount.amount', 'root:bootstrap.seat=a', 'root:presentation'}, names)
        new = rd.sdk_names(export('var', field='value'), {})
        self.assertEqual((sorted(new - names), sorted(names - new)),
                         (['Amount.kind=var', 'Amount.value'], ['Amount.amount']))

    def test_base_export_is_the_heads_own_the_cached_one_or_a_miss(self):
        with tempfile.TemporaryDirectory() as scratch:
            cache = Path(scratch)
            head = {'schema': {}, 'bootstrap': {}}
            self.assertIs(rd.cached_export('k1', 'k1', head, cache), head)
            self.assertIsNone(rd.cached_export('k2', 'k1', head, cache))
            self.assertIsNone(rd.cached_export('k1', None, head, cache))
            (cache / 'k2.json').write_text(json.dumps({'schema': {'x': 1}, 'bootstrap': {}}))
            self.assertEqual(rd.cached_export('k2', 'k1', head, cache)['schema'], {'x': 1})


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


if __name__ == '__main__':
    unittest.main()
