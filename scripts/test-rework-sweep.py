#!/usr/bin/env python3
"""Focused self-tests for fixed inputs, phase changes, admission and source metrics."""
from collections import Counter
from contextlib import redirect_stderr, redirect_stdout
import hashlib
import importlib.util
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from rework_sweep_diagnostics import UNASSIGNED, families, other_class, rejection_phase
from rework_sweep_guardrails import (KIR_VARIANT_ENUMS, binder_guardrails, compiler_raw_control_peel_sites, guardrails,
                                     rust_source, single_producer_kir_variants)

spec = importlib.util.spec_from_file_location('rework_sweep', Path(__file__).with_name('rework-sweep.py'))
sweep = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sweep)


def deck(deck_id, name, oid, quantity=100):
    return {'id': deck_id, 'name': name, 'cards': [{'oracle_id': oid, 'quantity': quantity}]}


class SweepTests(unittest.TestCase):
    def setUp(self):
        sandbox = tempfile.TemporaryDirectory()
        self.addCleanup(sandbox.cleanup)
        self.out = Path(sandbox.name)

    def write_coverage(self, cases, receipts=None):
        header = {'corpus': {'sha256': 'source'}, 'paperEvidence': {'sha256': 'evidence'},
                  'rules': {'edition': 'test'}, 'scope': 'test'}
        archive = self.out / 'archive.jsonl'
        receipts = receipts or self.out / 'coverage'
        receipts.mkdir()
        archive_rows = [{'oracleIdentity': oid, 'status': flags.get('status', 'parsed'),
                         'source': {'legalities': {'commander': legality}}}
                        for oid, legality, _, _, flags in cases]
        archive.write_text(''.join(json.dumps(row) + '\n' for row in [header, *archive_rows]))
        legal = Counter(status for _, legality, status, _, _ in cases if legality == 'legal')
        sweep.write_json(receipts / 'summary.json', {
            'archive_sha256': sweep.sha256(archive), 'total': len(cases), 'commander_legal': legal.total(),
            'lowered_validated': legal[sweep.SUPPORTED], 'statuses': dict(legal),
        })
        (receipts / 'records.tsv').write_text('oracle_id\tname\tstatus\treason\n' + ''.join(
            f'{oid}\tName\t{status}\t{reason}\n' for oid, _, status, reason, _ in cases))
        (receipts / 'blockers.tsv').write_text('oracle_id\tcommander_legal\tkind\tblock\tcode\n')
        return archive, receipts

    def sweep_args(self, archive, receipts, output):
        args = ['--archive', str(archive), '--out', str(output),
                '--baseline-coverage', str(receipts), '--baseline-source', str(self.out)]
        for name in ('pool-a', 'pool-b', 'pool-b-control'):
            path = self.out / name
            path.write_text('{}')
            args.extend([f'--{name}', str(path)])
        self.write_guardrail_sources(self.out / 'packages/game-engine/crates')
        return args

    def test_whole_archive_phases_and_other_with_physical_quantities(self):
        cases = [
            ('yes', 'legal', sweep.SUPPORTED, '', {}),
            ('read', 'legal', 'unsupported', 'keyword:fuse', {'status': 'unsupported'}),
            ('resolve', 'legal', 'unsupported', 'resolve:unbound', {}),
            ('other', 'legal', 'unsupported', 'compose.step.set-pt', {}),
            ('account', 'legal', 'unsupported', 'account:account_pronoun_not_direct', {}),
            ('check', 'legal', 'unsupported', 'check:typed-diagnostic', {}),
            ('admission', 'legal', 'unsupported', 'admission:tagged', {}),
            ('nonlegal', 'not_legal', sweep.SUPPORTED, '', {}),
        ]
        archive, receipts = self.write_coverage(cases)
        measured, _ = sweep.measure_coverage(archive, receipts, Counter(read=4, other=3, account=5, missing=2))
        self.assertEqual(measured.report['statuses'][sweep.SUPPORTED], 2)
        self.assertEqual(measured.report['rejections']['read'],
                         {'archive_cards': 1, 'legal_cards': 1, 'rankable_slots': 6})
        self.assertEqual(measured.report['rejections']['resolve']['legal_cards'], 1)
        self.assertEqual(measured.report['rejections']['check']['legal_cards'], 1)
        self.assertEqual(measured.report['rejections']['admission']['legal_cards'], 1)
        other = measured.report['other']
        self.assertEqual(other['subclasses']['Continuous effects created at resolution'],
                         {'legal_cards': 1, 'rankable_slots': 3})
        # A Rust-tagged resolve rejection has no archive residual to explain it.
        self.assertEqual(other['legal_cards'], 3)
        # A block-account decline has its own family, outside Other.
        self.assertEqual(measured.report['account_families'],
                         {'Account: object references and antecedents':
                          {'legal_cards': 1, 'rankable_slots': 5}})
        archive.write_text(archive.read_text() + '\n')
        with self.assertRaisesRegex(ValueError, 'SHA-256 mismatch'):
            sweep.measure_coverage(archive, receipts, Counter())

    def test_legacy_phase_uses_archive_residuals_before_rust_diagnostics(self):
        cases = [
            ('keyword:fuse', {'diagnostic:unparsed-face', 'face:unparsed', 'status:unparsed'}, 'read'),
            ('source.face:loyalty_defense_or_inconsistent_color_indicator', {'status:unparsed'}, 'read'),
            ('keyword:fuse', {'archive_excluded:no-eligible-paper-printing'}, 'read'),
            ('source.layout:layout_class', {'spans:block has no recorded source tokens'}, 'resolve'),
            ('composition:kernel_cell_is_not_audited_test', set(), 'check'),
            ('composition:unsupported_kernel_operation_test', set(), 'check'),
            ('compose.control:kir_unsupported_kernel_operation_test', set(), 'check'),
            ('ref:attached-to:triggered', set(), 'elaborate'),
            ('compose.effects:a_printed_number_is_absent_from_the_ast', set(), 'elaborate'),
            ('resolve:unbound', set(), 'resolve'),
        ]
        for reason, residuals, phase in cases:
            with self.subTest(reason=reason, residuals=residuals):
                self.assertEqual(rejection_phase(reason, residuals), phase)

    def test_other_classifier_groups_unanimous_codes_and_preserves_remainder(self):
        cases = [
            (['compose.step.set-pt', 'compose.step.colors'], 'Continuous effects created at resolution'),
            (['trigger.what:event_object_card', 'operand:amount'], 'References and operands'),
            (['compose.step.unimplemented'], 'Verbs with no IR'),
            (['compose.step.create-role', 'operand:token'], 'Token specifications'),
            (['compose.step.set-pt', 'operand:amount'], 'Remainder'),
            (['operand:duration', 'compose.step.optional'], 'Remainder'),
            (['diagnostic-without-a-known-family'], 'Remainder'),
        ]
        for codes, expected in cases:
            with self.subTest(codes=codes):
                self.assertEqual(other_class(codes), expected)

    def test_account_declines_have_named_families(self):
        cases = [
            ('account:account_pronoun_not_direct', 'Account: object references and antecedents'),
            ('account:account_rest_group', 'Account: object references and antecedents'),
            ('account:account_player_that_player_ambiguous', 'Account: player references and relations'),
            ('account:account_relation_owner_of', 'Account: player references and relations'),
            ('account:account_binding_x_unannounced', 'Account: bound values, amounts and choices'),
            ('account:account_spans_sentences', 'Account: printed sentence and symbol coverage'),
            ('account:account_symbols_unread', 'Account: printed sentence and symbol coverage'),
            # Codes an earlier family already names keep it.
            ('account:account_ref_replacement', 'Replacement and prevention'),
        ]
        source = {'layout': 'normal', 'type_line': 'Instant'}
        for code, expected in cases:
            with self.subTest(code=code):
                self.assertEqual(families(code, 'primary', None, source, []), {expected})
        self.assertEqual(families('diagnostic-without-a-known-family', 'primary', None, source, []),
                         {UNASSIGNED})

    def test_held_out_snapshots_only_contribute_aggregate_slots(self):
        a = deck(1, 'Pool A deck', 'supported')
        active = deck(1, 'Training deck', 'blocked')
        held = deck(2, 'Private held-out deck', 'heldout-identity', 9)
        held_blocked = deck(4, 'Second private deck', 'blocked', 13)
        pools = {sweep.POOL_A: [a], sweep.TRAIN: [active], sweep.HELD: [held, held_blocked],
                 sweep.CONTROL: [active, deck(3, 'Control deck', 'blocked')],
                 sweep.HELD_CONTROL: [held, held_blocked]}
        self.assertEqual(sweep.pool_report([held], {'heldout-identity'}), {'compiled_slots': 9, 'total_slots': 9})
        inspected = sweep.rankable_decks(pools)
        self.assertEqual([d['name'] for _, d in inspected], [a['name'], active['name'], 'Control deck'])

        def inspect(cmd, _):
            path = Path(cmd[-1])
            self.assertNotIn(held['name'], path.read_text())
            self.assertNotIn('heldout-identity', path.read_text())
            return {'bulk_manifest_sha256': 'pin', 'catalog_digest': 'digest', 'decks': []}

        with patch.object(sweep, 'invoke', side_effect=inspect) as invoke:
            sweep.run_admission('sim', 'bulk', {'manifest_sha256': 'pin', 'catalog_digest': 'digest'},
                                inspected, self.out)
        invoke.assert_called_once()

        archive, receipts = self.write_coverage([
            ('supported', 'legal', sweep.SUPPORTED, '', {}),
            ('heldout-identity', 'legal', sweep.SUPPORTED, '', {}),
            ('blocked', 'legal', 'unsupported', 'compose.step.set-pt', {}),
        ])
        output = self.out / 'report'
        args = self.sweep_args(archive, receipts, output)
        with (patch.object(sweep, 'load_pools', return_value=pools),
              redirect_stdout(StringIO())):
            self.assertEqual(sweep.main(args), 0)
        json_report = (output / 'report.json').read_text()
        md_report = (output / 'report.md').read_text()
        results = json.loads(json_report)['runs']['baseline']['pools']
        for pool in (sweep.HELD, sweep.HELD_CONTROL):
            self.assertEqual(results[pool], {'compiled_slots': 9, 'total_slots': 22})
        self.assertEqual(results[sweep.TRAIN]['deck_scores'][0]['name'], active['name'])
        for report in (json_report, md_report):
            for deck_name in (held['name'], held_blocked['name']):
                self.assertNotIn(deck_name, report)
        self.assertNotIn('heldout-identity', json_report)
        self.assertIn('| 9 / 22 |', md_report)
        self.assertNotIn('| 9 / 9 |', md_report)
        self.assertNotIn('| 0 / 13 |', md_report)

    def test_invalid_candidate_writes_both_comparison_reports_before_failure(self):
        case = ('card', 'legal', sweep.SUPPORTED, '', {})
        archive, receipts = self.write_coverage([case])
        _, candidate = self.write_coverage(
            [('card', 'legal', 'invalid', 'ir:failed-validation', {})], self.out / 'candidate-coverage')
        output = self.out / 'report'
        args = self.sweep_args(archive, receipts, output) + [
            '--candidate-coverage', str(candidate), '--candidate-source', str(self.out)]
        pools = {sweep.POOL_A: [deck(1, 'Pool A deck', 'card')],
                 sweep.TRAIN: [deck(2, 'Training deck', 'card')],
                 sweep.HELD: []}
        stderr = StringIO()
        with (patch.object(sweep, 'load_pools', return_value=pools),
              redirect_stdout(StringIO()), redirect_stderr(stderr)):
            self.assertEqual(sweep.main(args), 2)
        self.assertIn('invalid IR records in candidate (1)', stderr.getvalue())
        report = sweep.read_json(output / 'report.json')
        self.assertEqual(report['runs']['baseline']['statuses']['invalid'], 0)
        self.assertEqual(report['runs']['candidate']['statuses']['invalid'], 1)
        self.assertEqual(report['comparison']['legal_losses'], 1)
        self.assertEqual(report['comparison']['legal_phase_transitions'], [
            {'before': sweep.SUPPORTED, 'after': 'invalid', 'cards': 1},
        ])
        markdown = (output / 'report.md').read_text()
        self.assertIn('| lowered_validated | invalid | 1 |', markdown)
        self.assertIn('| invalid | 1 |', markdown)

    def test_bulk_rejects_mismatched_archive_payload_and_coverage(self):
        catalog = self.out / 'catalog.json'
        catalog.write_text('{}')
        index = self.out / 'index.json'
        sweep.write_json(index, {'rows': [
            {'oracle_id': 'card', 'status': sweep.SUPPORTED, 'reason_code': None,
             'facts': {'commander_legality': 'legal'}},
        ]})
        manifest = self.out / 'manifest.json'
        sweep.write_json(manifest, {
            'archive_sha256': 'archive-pin', 'catalog_digest': 'digest', 'producer_build_id': 'producer',
            **{path.stem: {'sha256': sweep.sha256(path), 'bytes': path.stat().st_size}
               for path in (catalog, index)},
        })
        report = {'archive_sha256': 'archive-pin'}
        records = {'card': (sweep.SUPPORTED, '')}
        self.assertEqual(sweep.verify_bulk(self.out, report, records, {'card'})['catalog_digest'], 'digest')
        with self.assertRaisesRegex(ValueError, 'bulk archive SHA-256 mismatch'):
            sweep.verify_bulk(self.out, {'archive_sha256': 'wrong'}, records, {'card'})
        with self.assertRaisesRegex(ValueError, 'bulk index/coverage identity mismatch'):
            sweep.verify_bulk(self.out, report, {'wrong': records['card']}, {'card'})
        with self.assertRaisesRegex(ValueError, 'bulk index disagrees with coverage or Commander legality'):
            sweep.verify_bulk(self.out, report, records, set())
        catalog.write_text('[]')
        with self.assertRaisesRegex(ValueError, 'bulk catalog payload mismatch'):
            sweep.verify_bulk(self.out, report, records, {'card'})

    def test_admission_rejects_mismatched_artifact_and_slot_counts(self):
        path = self.out / 'admission.json'
        artifact = {'manifest_sha256': 'pin', 'catalog_digest': 'digest'}
        decks = [(sweep.POOL_A, deck(7, 'Rankable deck', 'card'))]
        row = {'id': 1, 'name': 'Rankable deck', 'compiled_slots': 100, 'total_slots': 100,
               'status': 'admitted', 'deck_issues': [], 'card_gaps': []}
        sweep.write_json(path, {**artifact, 'decks': [row]})
        self.assertEqual(sweep.admission_report(path, artifact, decks, {'card'}), {(sweep.POOL_A, 7): row})
        with self.assertRaisesRegex(ValueError, 'different artifact identity'):
            sweep.admission_report(path, {**artifact, 'manifest_sha256': 'wrong'}, decks, {'card'})
        with self.assertRaisesRegex(ValueError, 'admission disagrees with coverage'):
            sweep.admission_report(path, artifact, decks, set())

    def test_gains_and_losses_survive_an_equal_total_and_corpus_changes_fail(self):
        report = {'pools': {}, 'guardrails': {
            **{key: {'count': 1} for key in ('kernel_cells', 'undeclared_or_decomposable_builtins',
                                            'mirrored_shape_guards', 'routing_ladder_pairs',
                                            'runtime_private_library_continuation_sites',
                                            'runtime_specialist_replacement_sites',
                                            'worker_resume_ipc_sites',
                                            'runtime_bridge_references', 'library_continuation_block_copies',
                                            'dead_instruction_contracts', 'dead_effect_carriers', 'redundant_loss_trace_records',
                                            'compiler_wording_duplication',
                                            'compiler_step_table_sites', 'compiler_trigger_dispatch_sites',
                                            'compiler_declared_clause_sites', 'compiler_unproved_symbol_readings',
                                            'compiler_raw_resolution_readers', 'compiler_raw_library_look_sites',
                                            'compiler_raw_library_shape_sites',
                                            'compiler_raw_operand_retirement_sites',
                                            'compiler_json_lowering_sites',
                                            'compiler_sentence_carrier_sites',
                                            'compiler_block_header_sites',
                                            'compiler_raw_static_carrier_sites',
                                            'compiler_serialized_field_admission_sites',
                                            'compiler_r5_ingest_bridge_sites',
                                            'compiler_duplicate_archive_reader_sites',
                                            'compiler_raw_account_resolution_sites', 'compiler_raw_printed_clause_sites',
                                            'compiler_raw_reveal_prefix_sites', 'compiler_raw_control_peel_sites',
                                            'compiler_raw_restriction_sites', 'compiler_raw_source_proof_sites',
                                            'compiler_production_json_sites',
                                            'compiler_raw_trigger_sites', 'compiler_trigger_mirror_sites',
                                            'compiler_step_mirror_sites', 'compiler_cost_mirror_sites', 'compiler_keyword_mirror_sites',
                                            'closed_delayed_event_variants', 'closed_object_sets',
                                            'split_destruction_route', 'compiler_source_action_sites', 'compiler_source_search_sites',
                                            'dead_status_proposal_sites', 'split_token_creation_route', 'split_tap_status_route',
                                            'dead_life_freeze_state_sites',
                                            'split_entry_proposal_sites', 'unselected_mana_payment_proposal_sites',
                                            'closed_group_node_references',
                                            'closed_kir_vocabulary', 'direct_kernel_routes', 'sampled_world_shortcuts',
                                            'closed_mana_restrictions', 'binder_fields',
                                            'retired_cut_references', 'old_cut_whole_archive_sites')},
            'mechanic_named_variants': {'Verb': {'count': 1, 'names': ['Dash']}},
        }}
        old = sweep.Measurement(report, {'a', 'b'}, {'a'}, ('corpus',), {'a': sweep.SUPPORTED, 'b': 'resolve'})
        new = sweep.Measurement(report, {'a', 'b'}, {'b'}, ('corpus',), {'a': 'check', 'b': sweep.SUPPORTED})
        compared = sweep.compare(old, new)
        self.assertEqual((compared['legal_gains'], compared['legal_losses']), (1, 1))
        self.assertEqual(compared['legal_phase_transitions'], [
            {'before': sweep.SUPPORTED, 'after': 'check', 'cards': 1},
            {'before': 'resolve', 'after': sweep.SUPPORTED, 'cards': 1},
        ])
        with self.assertRaisesRegex(ValueError, 'identical corpus'):
            sweep.compare(old, new._replace(corpus=('different',)))

    def test_seeded_qualification_requires_distinct_seeds_and_native_admission(self):
        path = self.out / 'games.json'
        game = {'deck_id': 7, 'seed': 123, 'status': 'complete'}
        pin = hashlib.sha256(b'configuration').hexdigest()
        receipt = {'manifest_sha256': 'manifest', 'configuration_sha256': pin,
                   'games': [game, {**game, 'seed': 456, 'status': 'censored'}]}
        path.write_text(json.dumps(receipt))
        stats = sweep.qualification_report(path, receipt, {7}, {7})
        self.assertEqual(stats['decks_with_complete_seeded_game'], 1)
        self.assertEqual(stats['deck_game_outcomes'], {'complete': 1, 'censored': 1, 'failed': 0})
        with self.assertRaisesRegex(ValueError, 'invalid seeded qualification row'):
            sweep.qualification_report(path, receipt, {7}, set())
        receipt['games'].append(game)
        path.write_text(json.dumps(receipt))
        with self.assertRaisesRegex(ValueError, 'invalid seeded qualification row'):
            sweep.qualification_report(path, receipt, {7}, {7})

    def write_guardrail_sources(self, crates):
        fixtures = {
            'contracts/src/lib.rs': '''
                enum KeywordAbility { Flying, #[serde(rename = "first strike")] FirstStrike, Deathtouch }
                impl Instruction {
                    fn target_destroy(&self) -> Option<u32> { None }
                    fn set_damage(&self) -> Option<u32> { None }
                }
            ''',
            'contracts/src/kir/verbs.rs': '''
                enum BuiltinId { Proliferate }
                enum DelayedEvent { NextEndStepAfterDash, NextTurn }
                enum Verb { Draw, Fight, CreateMyriadToken { fields: BTreeMap<u32, u32> }, ExileMyriadTokens {} }
                enum Node { Seq, StormCopy }
                enum StaticEffect { Continuous }
                enum StaticRule { Cast }
                enum Atom { Type }
                enum Destination { Battlefield }
                enum ChoiceSubjects { Objects }
                enum SubjectChoiceAction { Attach }
                enum EventPattern { Cast }
                enum Payment { Mana }
                enum Amount { Fixed }
            ''',
            'contracts/src/kir/tiers.rs': 'enum Cell { Draw, Dash }',
            'contracts/src/kir/check/mod.rs': '''
                fn cell() { /* /* nested */ Cell::Dash */ let _ = Cell::Draw; }
            ''',
            'compiler/src/compose.rs': '''
                // "shape outside the lowering mirror"
                fn gap() { let _ = "shape outside the lowering mirror"; }
            ''',
            'core/src/engine/kir/mod.rs': '''
                enum Stage { Leaf, MyriadDefender }
                fn execute_kernel() { self
                    .execute_removal_instruction(frame, instruction); self.execute_set_damage(frame); }
            ''',
            'core/src/engine/removal.rs': '''
                fn execute_removal_instruction(instruction: Instruction) { instruction.target_destroy(); }
            ''',
            'core/src/engine/wipes.rs': '''
                fn execute_set_damage(frame: Resolving) { self.wipe_damage_spec(frame); }
                fn wipe_damage_spec(frame: Resolving) { self.frame_instruction(frame).set_damage(); }
            ''',
            'core/src/engine/event.rs': '''
                enum ProposedEvent { CreateEncoreTokens }
                enum EventOutcome { DeathtouchWindowConsumed }
            ''',
            'view/src/model.rs': 'enum Reason<S: Space> { MyriadDefender, Priority }',
        }
        for name, contents in fixtures.items():
            path = crates / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(contents)

    def test_rust_guardrails_detect_keyword_and_legacy_forwarding(self):
        self.write_guardrail_sources(self.out)
        result = guardrails(self.out)
        self.assertEqual(result['kernel_cells']['names'], ['Draw'])
        self.assertEqual(result['mirrored_shape_guards']['count'], 1)
        self.assertEqual(result['routing_ladder_pairs']['count'], 2)
        self.assertEqual(result['routing_ladder_pairs']['pairs'][1]['helpers'], ['set_damage'])
        groups = result['mechanic_named_variants']
        self.assertEqual(groups['Verb']['names'], ['CreateMyriadToken', 'ExileMyriadTokens'])
        self.assertEqual(groups['interpreter stages']['count'], 1)
        self.assertIn('Fight', groups['Verb']['all_variants'])
        self.assertEqual(groups['Node']['names'], ['StormCopy'])
        self.assertEqual(groups['EventOutcome']['names'], ['DeathtouchWindowConsumed'])

    def test_single_producer_counts_construction_sites_only(self):
        groups = {group: [] for group in KIR_VARIANT_ENUMS}
        groups['Verb'] = ['Draw', 'Fight']
        sources = {'compiler/src/rules.rs': """
fn lower(value: Verb) -> Verb {
    if let Verb::Draw { .. } = value {}
    let checked = matches!(value, Verb::Draw { .. } | Verb::Fight {});
    match value {
        Verb::Draw { .. } => Verb::Draw { amount: 1 },
        Verb::Fight {} => Verb::Fight {},
        _ => Verb::Fight {},
    }
}
#[cfg(test)]
mod tests { fn test() { let _ = Verb::Draw { amount: 2 }; } }
"""}
        self.assertEqual(single_producer_kir_variants(sources, groups),
                         {'Verb::Draw': 'compiler/src/rules.rs:6'})

    def test_single_producer_counts_constructions_in_block_arm_bodies(self):
        groups = {group: [] for group in KIR_VARIANT_ENUMS}
        groups['Verb'] = ['Draw', 'Fight']
        sources = {'compiler/src/rules.rs': """
fn lower(value: Verb) -> Verb {
    match value {
        Verb::Fight {} => {
            let amount = 1;
            Verb::Draw { amount }
        }
        Verb::Draw { amount } => Verb::Fight {},
        _ => Verb::Fight {},
    }
}
"""}
        self.assertEqual(single_producer_kir_variants(sources, groups),
                         {'Verb::Draw': 'compiler/src/rules.rs:6'})

    def test_single_producer_counts_constructions_after_a_leading_matches_guard(self):
        groups = {group: [] for group in KIR_VARIANT_ENUMS}
        groups['Verb'] = ['Draw', 'Fight']
        sources = {'compiler/src/rules.rs': """
fn lower(value: Verb, x: &X) -> Verb {
    match value {
        Verb::Fight {} => {
            if !matches!(x, X::A(y) if matches!(y.as_str(), "a" | "b")) {
                return Verb::Fight {};
            }
            Verb::Draw { amount: 1 }
        }
        _ => Verb::Fight {},
    }
}
"""}
        self.assertEqual(single_producer_kir_variants(sources, groups),
                         {'Verb::Draw': 'compiler/src/rules.rs:8'})

    def test_private_library_routes_exclude_tests_and_event_vocabulary(self):
        self.write_guardrail_sources(self.out)
        kir = self.out / 'core/src/engine/kir'
        (kir / 'mod.rs').write_text(
            '#[cfg(test)] mod tests;\n'
            'fn execute_kernel() { self.kernel_library(frame, verb); }\n'
            '#[cfg(test)] mod local { fn test() { self.kernel_library(frame, verb); } }\n')
        (kir / 'control').mkdir()
        (kir / 'control/procedure.rs').write_text(
            'fn procedure() { self.kernel_library(frame, verb); }\n')
        frame = kir.parent
        (frame / 'frame.rs').write_text(
            'impl Frame { fn active(&self) { let _ = Self::SampleSearch; } }\n')
        (frame / 'frame').mkdir()
        (frame / 'frame/model.rs').write_text('enum Frame {\n    SampleSearch { pool: Vec<Card> },\n}\n')
        (kir / 'exec').mkdir()
        (kir / 'exec/library.rs').write_text(
            'fn library_verb() { }\n'
            'fn offer() { let _ = ResolutionChoice::LookChooseHand; }\n'
            'fn sample() { let _ = Frame::SampleSearch; }\n'
            'fn settled() { let _ = ProposedEvent::ReorderLibraryTop; }\n')
        self.assertEqual(guardrails(self.out)['runtime_private_library_continuation_sites'], {
            'count': 7,
            'sites': ['core/src/engine/frame.rs:1', 'core/src/engine/frame/model.rs:2',
                      'core/src/engine/kir/control/procedure.rs:1',
                      *(f'core/src/engine/kir/exec/library.rs:{line}' for line in range(1, 4)),
                      'core/src/engine/kir/mod.rs:2'],
        })

    def test_specialist_replacement_guardrail_tracks_production_dispatch(self):
        self.write_guardrail_sources(self.out)
        source = self.out / 'core/src/engine'
        fixtures = {
            'effects.rs': 'struct DamageTransaction {}\n'
                          'fn settle() { self.commit_actual_damage(id); }\n'
                          '#[cfg(test)] mod tests { fn test() { self.damage_effect_step(); } }',
            'frame/model.rs': 'enum Frame {\n    ZoneChangeGroup { tx: Box<Group> },\n}',
            'zone_change.rs': 'fn complete_zone_change_group() {}',
            'regeneration.rs': 'fn regeneration_members() {}',
            'api/event_vocabulary.rs': 'enum AddedEvents {\n    ApplyDamageEffect { effect: Key },\n}',
            'kir/control/evaluated/perform.rs': 'fn run() { self.begin_kernel_damage(task); }',
            'events.rs': 'fn run() { self.prepare_zone_change_batch(cause, group); }\n'
                         '// self.replace_destruction(id);',
        }
        for path, content in fixtures.items():
            file = source / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(content)
        self.assertEqual(guardrails(self.out)['runtime_specialist_replacement_sites'], {
            'count': 8,
            'sites': [f'core/src/engine/{path}' for path in (
                'api/event_vocabulary.rs:2', 'effects.rs:1', 'effects.rs:2', 'events.rs:1',
                'frame/model.rs:2', 'kir/control/evaluated/perform.rs:1',
                'regeneration.rs:1', 'zone_change.rs:1')],
        })

    def test_worker_resume_ipc_guard_excludes_http_clock_and_test_oracles(self):
        crates = self.out / 'packages/game-engine/crates'
        self.write_guardrail_sources(crates)
        server = self.out / 'packages/game-server/src'
        server.mkdir(parents=True)
        ipc = server / 'ipc.rs'
        ipc.write_text(
            'enum WorkerCommand {\n    Resume { seat: u8 },\n    Clock { control: ClockControl },\n}\n'
            'enum WorkerReply { Resume { resume: Box<SeatResume> } }\n'
            'impl WorkerCommand { fn seat(self) { match self { Self::Resume { seat } => seat } } }\n'
            'fn dispatch() { (WorkerCommand::Resume { seat: 0 }, WorkerReply::Resume { resume }); }\n'
        )
        (server / 'http.rs').write_text(
            'fn resume(seat: u8) -> SeatResume { broker.resume(seat).await }\n'
            'fn endpoint() { router.route("/v1/matches/{id}/resume", get(resume)); }\n'
        )
        (server / 'worker.rs').write_text(
            'enum ClockControl { Resume }\n'
            'fn resume_clock() { let _ = ClockControl::Resume; }\n'
            '// WorkerCommand::Resume is retired\n'
            '#[cfg(test)] mod tests { fn oracle() { let _ = WorkerReply::Resume { resume }; } }\n'
        )
        self.assertEqual(guardrails(crates)['worker_resume_ipc_sites'], {
            'count': 4,
            'sites': [f'game-server/src/ipc.rs:{line}' for line in (2, 5, 6, 7)],
        })
        ipc.unlink()
        self.assertEqual(guardrails(crates)['worker_resume_ipc_sites'], {'count': 0, 'sites': []})

    def test_rust_guardrails_accept_zero_cells_after_table_removal(self):
        self.write_guardrail_sources(self.out)
        (self.out / 'contracts/src/kir/tiers.rs').write_text('struct Tiers;')
        with self.assertRaisesRegex(ValueError, 'cell references without declarations'):
            guardrails(self.out)
        (self.out / 'contracts/src/kir/check/mod.rs').write_text('fn check() {}')
        expected = guardrails(self.out)['kernel_cells']
        self.assertEqual(expected['count'], 0)
        self.assertEqual(expected['names'], [])

    def test_runtime_bridge_guardrail_counts_witnesses_and_ignores_comments(self):
        self.write_guardrail_sources(self.out)
        witness = self.out / 'witness/tests/cards.rs'
        witness.parent.mkdir(parents=True)
        witness.write_text(
            '// Event::Committed\n'
            'fn check() { game.events().iter().any(|e| matches!(e, Event::Committed { .. })); }\n'
            'fn move_() { actual.movement(); }\n'
        )
        metric = guardrails(self.out)['runtime_bridge_references']
        self.assertEqual(metric['count'], 2)
        self.assertEqual(metric['families']['flat_commit_trace'],
                         {'count': 1, 'sites': ['witness/tests/cards.rs:2']})
        self.assertEqual(metric['families']['move_witness']['count'], 1)
        witness.unlink()
        self.assertEqual(guardrails(self.out)['runtime_bridge_references']['count'], 0)

    def test_runtime_bridge_guardrail_counts_replacement_order_error_text(self):
        self.write_guardrail_sources(self.out)
        path = self.out / 'core/src/engine/replacement.rs'
        path.write_text(
            '// ORDER_MARK and "replacement order required: " are old names\n'
            'const PREFIX: &str = "replacement order required: ";\n'
            'fn step() { replacement::requested_order(&message); }\n'
            'fn suspend() { format!("{ORDER_MARK}{}", serialized); }\n'
        )
        metric = guardrails(self.out)['runtime_bridge_references']
        self.assertEqual(metric['families']['replacement_order_error_text'], {
            'count': 3,
            'sites': [f'core/src/engine/replacement.rs:{line}' for line in (2, 3, 4)],
        })

    def test_closed_mana_guardrail_counts_variants(self):
        self.write_guardrail_sources(self.out)
        path = self.out / 'contracts/src/mana_spend.rs'
        path.write_text('pub enum ManaSpendRestriction { ActivatedAbility, SpellType { kind: CardKind } }\n')
        self.assertEqual(guardrails(self.out)['closed_mana_restrictions'],
                         {'count': 2, 'names': ['ActivatedAbility', 'SpellType']})
        path.write_text('pub struct ManaUnitRule { permit: Permit }\n')
        self.assertEqual(guardrails(self.out)['closed_mana_restrictions']['count'], 0)

    def test_sampled_world_guardrail_counts_defaults_and_rebuilds(self):
        self.write_guardrail_sources(self.out)
        world = self.out / 'core/src/engine/search/world.rs'
        world.parent.mkdir(parents=True, exist_ok=True)
        world.write_text(
            'let game = RulesTxn::with_trace(prepared, TraceMode::Off);\n'
            '// attached_to: None\n'
            'let timestamp = game.allocate_timestamp(None);\n'
            'Object { counters: vec![], ..projected };\n'
        )
        self.assertEqual(guardrails(self.out)['sampled_world_shortcuts']['count'], 3)
        world.write_text('let game = RulesTxn::with_trace(prepared, TraceMode::Off);\n'
                         'game.rules_mut().cast_history = projection.history;\n')
        self.assertEqual(guardrails(self.out)['sampled_world_shortcuts']['count'], 0)
        world.write_text('let game = RulesTxn::with_trace(prepared, TraceMode::Off);\n'
                         'projection.install_history(&mut self.game, &self.mapping)?;\n')
        self.assertEqual(guardrails(self.out)['sampled_world_shortcuts']['count'], 0)

    def test_library_continuation_guardrail_excludes_other_commander_choices(self):
        self.write_guardrail_sources(self.out)
        engine = self.out / 'core/src/engine'
        (engine / 'actions.rs').write_text(
            'enum ResolutionChoice { Search { source_block: u32 }, Subjects {} }\n')
        (engine / 'commander.rs').write_text(
            'enum CommanderContinuation { BoardReturn { source_block: u32 },\n'
            '    Search { source_block: u32 }, LookHand {} }\n')
        sample = engine / 'seat_sample.rs'
        sample.write_text('struct SearchSample { source_block: u32 }\n')
        self.assertEqual(guardrails(self.out)['library_continuation_block_copies'], {
            'count': 3, 'names': ['CommanderContinuation::Search', 'ResolutionChoice::Search', 'SearchSample'],
        })
        sample.write_text('struct SearchSample { player: PlayerId }\n')
        self.assertEqual(guardrails(self.out)['library_continuation_block_copies']['count'], 2)

    def test_compiler_wording_guardrail_counts_both_history_recognizers_and_phrase_paths(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        activation = compose / 'activation_restrictions.rs'
        activation.write_text(
            'fn condition(path: &str) -> Result<(Cond, Vec<String>), Failure> {}\n'
            'fn combinations() {}\nfn term_phrases() {}\nfn turn_fact() {}\n'
            'if line.ends_with(&format!("Activate only {joined}.")) {}\n'
            '// fn turn_fact() {}\n')
        events = compose / 'events.rs'
        events.write_text('fn turn_history(raw: &Value) -> Option<Intervening> {}\n')
        self.assertEqual(guardrails(self.out)['compiler_wording_duplication']['count'], 6)
        activation.write_text('fn condition(ast: &Condition) -> Result<Cond, Failure> {}\n')
        events.write_text('fn intervening(ast: &Condition) { turn_facts::lower(ast); }\n')
        self.assertEqual(guardrails(self.out)['compiler_wording_duplication'], {'count': 0, 'sites': []})

    def test_compiler_step_table_guardrail_counts_declarations_and_routes(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        composer = compose.with_suffix('.rs')
        composer.write_text('enum Part {\n    Table(Vec<serde_json::Value>),\n}\n'
                            'fn route() { Part::Table(steps::lower()); }\n'
                            '// Part::Table(steps::claims())\n')
        steps = compose / 'steps.rs'
        steps.write_text('fn predefined_tokens() {}\nfn claims() {}\nfn lower() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_step_table_sites']['count'], 6)
        composer.write_text('fn route() { lower_step(effect); }\n')
        steps.write_text('fn declared_shuffle() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_step_table_sites'], {'count': 0, 'sites': []})

    def test_trigger_dispatch_guardrail_counts_lowerings_beside_the_typed_owner(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        events = compose / 'events.rs'
        events.write_text(
            'use ast::Trigger as T;\n'
            'fn pattern(t: &ast::Trigger) -> Result<EventPattern, Failure> {\n'
            '    match t { T::Enters(e) => Ok(EventPattern::Enters {}), _ => tagged(&raw["trigger"]) }\n}\n'
            'fn general(raw: &Value) -> Option<EventPattern> { raw.get("trigger"); None }\n'
            'fn intervening(c: &Value) -> Result<Intervening, Failure> {}\n'
            'fn board(c: &Value) -> Result<kir::Intervening, Failure> {}\n'
            '// fn lower(t: &ast::Trigger::Dies(d)) -> EventPattern {}\n')
        (self.out / 'compiler/src/rules').mkdir(parents=True, exist_ok=True)
        (self.out / 'compiler/src/rules/triggers.rs').write_text(
            'fn lower_trigger(t: &ast::Trigger) -> Result<TriggeredAbility, Failure> {\n'
            '    if let ast::Trigger::Dies(d) = t { SourceCondition::WasCast {}; }\n}\n'
            'fn scope(c: &TriggerCondition) -> Scope { "trigger"; }\n'
            'fn stray(c: &ast::Condition) -> Result<Cond, Failure> {\n'
            '    let site = condition::Site { you: PlayerExpr::you(Context::Triggered), event_player: Some(role) };\n'
            '    condition::lower(&site, "", c)\n}\n'
            'fn admit(c: &Cond, p: &EventPattern) { kir::check_cond(kir::CondSite::Trigger { pattern: p }, c); }\n'
            'fn statik(c: &ast::Condition) -> Result<Cond, Failure> {\n'
            '    let site = condition::Site { you: PlayerExpr::you(Context::Static), event_player: None };\n'
            '    condition::lower(&site, "", c)\n}\n')
        found = guardrails(self.out)['compiler_trigger_dispatch_sites']
        self.assertEqual(found['count'], 6)
        self.assertEqual([site.split()[-1] for site in found['sites']],
                         ['pattern', 'general', 'board', 'lower_trigger', 'stray', 'admit'])
        events.write_text(
            'fn pattern(t: &ast::Trigger) -> Result<EventPattern, Failure> {\n'
            '    match t { ast::Trigger::Enters(e) => enters(e), _ => Err(reject()) }\n}\n'
            'fn enters(e: &ast::TriggerEnters) -> Result<EventPattern, Failure> {}\n'
            'fn intervening(c: &ast::Condition, p: &EventPattern) -> Result<Cond, Failure> {\n'
            '    let site = condition::Site { event_player: Some(role) };\n'
            '    let cond = condition::lower(&site, "", c)?;\n'
            '    kir::check_cond(kir::CondSite::Trigger { pattern: p }, &cond)\n}\n')
        (self.out / 'compiler/src/rules/triggers.rs').write_text('fn scope() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_trigger_dispatch_sites'], {'count': 0, 'sites': []})

    def test_compiler_declared_clause_guardrail_counts_both_shortcuts(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        composer = compose.with_suffix('.rs')
        composer.write_text('fn route() { steps::declared_shuffle(); steps::declared_sacrifice_result(); }\n'
                            '// steps::declared_shuffle()\n')
        steps = compose / 'steps.rs'
        steps.write_text('fn declared_shuffle() {}\nfn declared_sacrifice_result() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_declared_clause_sites']['count'], 4)
        composer.write_text('fn route() { append_effects(); }\n')
        steps.unlink()
        self.assertEqual(guardrails(self.out)['compiler_declared_clause_sites'], {'count': 0, 'sites': []})

    def test_compiler_unproved_symbol_guardrail_needs_the_called_comparison(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        account = compose / 'block_account.rs'
        account.write_text('const FIELDS: &[&str] = &["symbols"];\n'
                           'fn face_account() { spans(); }\n'
                           'fn cost(c: &str) -> bool { matches!(c, "tap-self") }\n'
                           'const EFFECTS: &[&str] = &["get-counters"];\n'
                           '// "symbols" in a comment\n')
        found = guardrails(self.out)['compiler_unproved_symbol_readings']
        self.assertEqual([site.split()[-1] for site in found['sites']], ['symbols', 'tap-self', 'get-counters'])
        account.write_text('const FIELDS: &[&str] = &["symbols"];\n'
                           'fn face_account() { let _ = printed_symbols(v); }\n'
                           'fn read_symbols() { ("tap-self", "get-counters", "symbols"); }\n')
        self.assertEqual(guardrails(self.out)['compiler_unproved_symbol_readings']['count'], 3)
        account.write_text('const FIELDS: &[&str] = &["symbols"];\n'
                           'fn face_account() { if let Err(decline) = printed_symbols(v) { return; } }\n'
                           'fn read_symbols() { ("tap-self", "get-counters", "symbols"); }\n')
        self.assertEqual(guardrails(self.out)['compiler_unproved_symbol_readings'], {'count': 0, 'sites': []})
        account.write_text('fn face_account() { spans(); }\n'
                           'fn read_symbols() { ("tap-self", "get-counters", "symbols"); }\n')
        self.assertEqual(guardrails(self.out)['compiler_unproved_symbol_readings']['count'], 3)

    def test_typed_symbol_guardrail_requires_emission_collection_and_comparison(self):
        self.write_guardrail_sources(self.out)
        compiler = self.out / 'compiler/src'
        (compiler / 'compose').mkdir(parents=True, exist_ok=True)
        (compiler / 'resolution').mkdir(parents=True, exist_ok=True)
        visitor = self.out / 'oracle-ast/src/steps.rs'
        visitor.parent.mkdir(parents=True, exist_ok=True)
        account = compiler / 'compose/block_account.rs'
        inventory = compiler / 'resolution/span_fields.rs'
        emitted = ('enum PrintedSymbol { Mana, Tap, Energy }\n'
                   'fn visit() { (PrintedCarrier::Symbol(PrintedSymbol::Mana), '
                   'PrintedCarrier::Symbol(PrintedSymbol::Tap), '
                   'PrintedCarrier::Symbol(PrintedSymbol::Energy)); }\n')
        collected = ('fn new() { ability.visit_printed(|_, carrier| match carrier { '
                     'PrintedCarrier::Symbol(symbol) => result.symbols.push(symbol), }); }\n')
        checked = ('fn face_account() { let fields = SpanFields::new(typed); '
                   'if let Err(reason) = printed_symbols(&fields, text) { return; } }\n')
        reader = ('fn printed_symbols() { '
                  '(PrintedSymbol::Mana, PrintedSymbol::Tap, PrintedSymbol::Energy); }\n')
        visitor.write_text(emitted)
        inventory.write_text(collected)
        account.write_text(checked + reader)
        self.assertEqual(guardrails(self.out)['compiler_unproved_symbol_readings'], {'count': 0, 'sites': []})

        for producer, original, patch, expected in [
            (visitor, emitted, emitted.replace('PrintedCarrier::Symbol(PrintedSymbol::Energy)', 'dropped'), 1),
            (account, checked + reader, checked + reader.replace('PrintedSymbol::Energy', 'dropped'), 1),
            (account, checked + reader, checked.replace('if let Err(reason) =', 'let _ =') + reader, 3),
            (inventory, collected, collected.replace('result.symbols.push(symbol)', 'discard(symbol)'), 3),
        ]:
            producer.write_text(patch)
            count = guardrails(self.out)['compiler_unproved_symbol_readings']['count']
            self.assertEqual(count, expected)
            producer.write_text(original)

    def test_resolution_trigger_guardrails_count_raw_readers_and_closed_events(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        composer = compose.with_suffix('.rs')
        reader = compose / 'resolution_triggers.rs'
        delayed = self.out / 'contracts/src/kir/verbs.rs'
        composer.write_text('enum Part { Reflexive(ManaCost, serde_json::Value) }')
        reader.write_text('fn reflexive(s: &Value) {}\n'
                          'fn lower(s: &ast::Sentence) {}\n'
                          '// fn reflexive(s: &Value) {}\n')
        before = delayed.read_text()
        delayed.write_text(before.replace(
            'NextEndStepAfterDash, NextTurn',
            'NextEndStep, NextEndStepAfterExile { slot: u32 }, TargetLeavesAfterExilingSource { slot: u32 }'))
        report = guardrails(self.out)
        self.assertEqual(report['compiler_raw_resolution_readers']['count'], 2)
        self.assertEqual(report['closed_delayed_event_variants']['count'], 2)
        composer.write_text('enum Part { Reflexive(ManaCost, ast::Sentence) }')
        reader.write_text('fn reflexive(s: &ast::Sentence) {}')
        delayed.write_text(before)
        report = guardrails(self.out)
        self.assertEqual(report['compiler_raw_resolution_readers'], {'count': 0, 'sites': []})
        self.assertEqual(report['closed_delayed_event_variants'], {'count': 0, 'names': []})

    def test_raw_account_resolution_guardrail_counts_production_sites(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        resolution = self.out / 'compiler/src/resolution'
        compose.mkdir(parents=True, exist_ok=True)
        resolution.mkdir()
        account = compose / 'block_account.rs'
        reader = resolution.with_suffix('.rs')
        reader.write_text('fn read(v: &Value, key: &str) { v["steps"]; v.get(key); v.pointer("/steps"); }\n'
                          '#[cfg(test)]\nfn helper() {}\n'
                          'fn prove() { from_value(json!({})); archived(&v); }\n'
                          '#[cfg(test)]\nmod tests { fn test() { json!({}); } }\n')
        account.write_text('const FIELDS: &[&str] = &["steps"];\n'
                           'fn spans() { Regex::new("printed"); }\n'
                           '// v.get("steps");\n')
        (resolution / 'steps.rs').write_text('fn read(v: &Value) { v.get("steps"); v.get(0); }')
        (resolution / 'steps_tests.rs').write_text('fn witness() { json!({}); }')
        (resolution / 'vocabulary.rs').write_text('fn strict(v: Value) { from_value(v); }')
        report = guardrails(self.out)['compiler_raw_account_resolution_sites']
        self.assertEqual(report['count'], 9)
        self.assertIn('compiler/src/resolution.rs:4 archive shape', report['sites'])
        self.assertIn('compiler/src/resolution/steps.rs:1 literal field', report['sites'])
        account.write_text('fn spans() { printed_steps(); }')
        reader.write_text('fn prove(block: &ast::Ability) { typed_account(block); }')
        (resolution / 'steps.rs').write_text('fn read(steps: &[ast::Effect]) { steps.first(); }')
        self.assertEqual(guardrails(self.out)['compiler_raw_account_resolution_sites'],
                         {'count': 0, 'sites': []})

    def test_raw_printed_clause_guardrail_counts_production_sites(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        printed = compose / 'printed.rs'
        printed.write_text('fn test_proof(v: &Value) { v.pointer("/effect"); v["who"]; }\n'
                           '#[cfg(test)]\nmod tests { fn proof() { json!({}); } }\n')
        composer = compose.with_suffix('.rs')
        composer.write_text('fn check() { numbers_printed(line, raw.get()); }')
        sites = guardrails(self.out)['compiler_raw_printed_clause_sites']
        self.assertEqual(sites['count'], 4)
        self.assertIn('compiler/src/compose.rs:1 serialized carrier', sites['sites'])
        printed.write_text('fn test_proof(v: &ast::Ability) {}')
        composer.write_text('fn check() { printed::numbers_printed(line, block); }')
        self.assertEqual(guardrails(self.out)['compiler_raw_printed_clause_sites'],
                         {'count': 0, 'sites': []})

    def test_raw_library_look_guardrail_counts_module_paths_raw_readers_and_reencodings(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        verbs = self.out / 'compiler/src/rules/verbs'
        ingest = self.out / 'compiler/src/ingest'
        for directory in (compose, verbs, ingest):
            directory.mkdir(parents=True, exist_ok=True)
        composer = compose.with_suffix('.rs')
        library = verbs / 'library.rs'
        composer.write_text('mod private_look;\nfn route() { private_look::lower(); }\n'
                            '// private_look::lower()\n')
        (compose / 'old.rs').write_text('fn candidate(e: &[Value]) -> bool { e[0] == "look-at" }\n'
                                        'fn other(e: &Value) -> bool { e == "draw" }\n')
        library.write_text('fn pair(s: &[ast::Effect]) { if let [ast::Effect::LookAt(l)] = s {\n'
                           '    archived(&l.who); } }\nfn search() { archived(&x); }\n')
        (compose / 'block_account.rs').write_text('fn account(v: &Value) { "look-at"; }\n')
        (ingest / 'mirror.rs').write_text('fn mirror(v: &Value) { "look-at"; private_look(); }\n')
        found = guardrails(self.out)['compiler_raw_library_look_sites']
        self.assertEqual(found['sites'], ['compiler/src/compose.rs:1', 'compiler/src/compose.rs:2',
                                          'compiler/src/compose/old.rs:1', 'compiler/src/rules/verbs/library.rs:2'])
        composer.write_text('fn route() { look::optional(); }\n')
        (compose / 'old.rs').unlink()
        library.write_text('fn pair(s: &[ast::Effect]) { if let [ast::Effect::LookAt(l)] = s { own(&l.who); } }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_library_look_sites'], {'count': 0, 'sites': []})

    def test_raw_library_shape_guardrail_counts_production_comparisons(self):
        self.write_guardrail_sources(self.out)
        verbs = self.out / 'compiler/src/rules/verbs'
        verbs.mkdir(parents=True, exist_ok=True)
        library = verbs / 'library.rs'
        library.write_text('#[cfg(test)]\nmod tests;\n'
                           'fn lower() { archived(zone) == json!({}); }\n'
                           'fn split() { zones.iter().map(archived); }\n'
                           '#[cfg(test)]\nmod local { fn test() { json!({}); } }\n')
        movement = verbs / 'move_zone.rs'
        movement.write_text('fn lower() { ast_is(to, json!({})); }\n')
        (verbs / 'other.rs').write_text('fn lower() { archived(zone); }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_library_shape_sites'], {
            'count': 5,
            'sites': ['compiler/src/rules/verbs/library.rs:3'] * 2
                     + ['compiler/src/rules/verbs/library.rs:4']
                     + ['compiler/src/rules/verbs/move_zone.rs:1'] * 2,
        })
        library.write_text('fn lower() { matches!(zone, Zone::Library); }\n')
        movement.write_text('fn lower() { matches!(zone, Zone::Hand); }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_library_shape_sites'], {'count': 0, 'sites': []})

    def test_raw_operand_retirement_guardrail_counts_archived_calls_and_spend_adapter(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        for directory in ('compose', 'rules/verbs'):
            (src / directory).mkdir(parents=True, exist_ok=True)
        activations = src / 'rules/activations.rs'
        printed = src / 'compose/printed.rs'
        activations.write_text('fn lower_spend_restriction() { archived(rider) == json!({}); }\n'
                               '#[cfg(test)]\nmod tests { fn test() { json!({}); } }\n')
        printed.write_text('fn f() { lower_spend_restriction(); json!({}); }\n')
        (src / 'compose/resolution_triggers.rs').write_text('fn f() { archived(step); }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_operand_retirement_sites'], {
            'count': 4,
            'sites': ['compiler/src/compose/printed.rs:1']
                     + ['compiler/src/rules/activations.rs:1'] * 3,
        })
        activations.write_text('fn lower_spend_rule() {}\n')
        printed.write_text('fn f() { lower_spend_rule(); }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_operand_retirement_sites'],
                         {'count': 0, 'sites': []})

    def test_sentence_carrier_guardrail_counts_mirror_and_modal_shapes(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        for directory in ('compose', 'ingest'):
            (src / directory).mkdir(parents=True, exist_ok=True)
        (src / 'ingest/mirror.rs').write_text('struct Sentence { steps: Vec<Effect> }\n')
        (src / 'compose.rs').write_text(
            'fn parts() { decode_sentence(raw); bindings.iter().map(archived); }\n'
            'fn typed(body: &ast::Sentence) {}\n'
            'struct Block { effects: Vec<serde_json::Value> }\n'
            '// decode_sentence and SentenceFields\n'
            '#[cfg(test)]\nmod tests { fn fixture() { decode_sentence(raw); } }\n')
        (src / 'compose/modal.rs').write_text('fn lower(count: &Value) { json!({}); }\n')
        (src / 'compose/antecedent_tests.rs').write_text('fn fixture() { decode_sentence(raw); }\n')
        self.assertEqual(guardrails(self.out)['compiler_sentence_carrier_sites'], {
            'count': 6,
            'sites': ['compiler/src/compose.rs:1'] * 2
                     + ['compiler/src/compose.rs:3']
                     + ['compiler/src/compose/modal.rs:1'] * 2
                     + ['compiler/src/ingest/mirror.rs:1'],
        })

    def test_block_header_guardrail_counts_only_live_mirrors_and_qualifiers(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        (src / 'compose').mkdir(parents=True, exist_ok=True)
        (src / 'compose.rs').write_text(
            'enum Block { Loyalty { cost: LoyaltyCost } }\n'
            'fn apply(raw: &serde_json::Value) { raw.get("during"); }\n'
            'fn typed(value: &ast::Ability) {}\n'
            '// Block::Triggered\n'
            '#[cfg(test)]\nmod tests { fn fixture() { raw.remove("grouping"); } }\n')
        (src / 'compose/events.rs').write_text('fn intervening(condition: &Value) {}\n')
        self.assertEqual(guardrails(self.out)['compiler_block_header_sites'], {
            'count': 5,
            'sites': ['compiler/src/compose.rs:1'] * 2
                     + ['compiler/src/compose.rs:2'] * 2
                     + ['compiler/src/compose/events.rs:1'],
        })

    def test_raw_static_carrier_guardrail_counts_lowering_inputs_only(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        (src / 'rules').mkdir(parents=True, exist_ok=True)
        (src / 'compose.rs').write_text('fn f() { lower_static(&effect, lowering, &site); }\n')
        (src / 'rules/statics.rs').write_text(
            'fn lower(raw: &serde_json::Value) { raw_items(raw, "effects"); }\n'
            '// json!({ "static": "as-enters" })\n'
            '#[cfg(test)]\nmod tests { fn fixture() { let _ = json!({}); } }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_static_carrier_sites'], {
            'count': 3,
            'sites': ['compiler/src/compose.rs:1'] + ['compiler/src/rules/statics.rs:1'] * 2,
        })

    def test_serialized_field_admission_guardrail_counts_live_legacy_uses(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        (src / 'ingest').mkdir(parents=True, exist_ok=True)
        (src / 'ingest/mirror.rs').write_text(
            'impl StepRead for ast::Effect {\n'
            '    fn unread(&self, read: &[&str]) { unread_key(archived(self), "effect", read); }\n'
            '}\n'
            '// TriggerRead::unread\n')
        (src / 'compose.rs').write_text(
            'fn f(step: &ast::Effect) { step.unread(&[]); step.first_unread_field(&[]); }\n'
            'fn unread(cost: &ast::Cost) { }\n'
            '#[cfg(test)]\nmod tests { fn archived() {} }\n')
        self.assertEqual(guardrails(self.out)['compiler_serialized_field_admission_sites'], {
            'count': 5,
            'sites': ['compiler/src/compose.rs:1', 'compiler/src/ingest/mirror.rs:1']
                     + ['compiler/src/ingest/mirror.rs:2'] * 3,
        })

    def test_r5_ingest_bridge_guardrail_counts_conversion_and_synthesized_fields(self):
        self.write_guardrail_sources(self.out)
        ingest = self.out / 'compiler/src/ingest'
        ingest.mkdir(parents=True, exist_ok=True)
        (ingest / 'mod.rs').write_text('fn read() { row.into_legacy(); }\n')
        (ingest / 'r5.rs').write_text('struct Record { _binding: serde::de::IgnoredAny }\n')
        (ingest / 'r6.rs').write_text(
            'fn into_legacy() {\n'
            '    let _ = Record { _binding: serde::de::IgnoredAny };\n'
            '    invalid("record", "unknown field `name`");\n'
            '}\n'
            '#[cfg(test)]\nmod tests { fn into_legacy() {} }\n')
        self.assertEqual(guardrails(self.out)['compiler_r5_ingest_bridge_sites'], {
            'count': 4,
            'sites': ['compiler/src/ingest/mod.rs:1', 'compiler/src/ingest/r6.rs:1',
                      'compiler/src/ingest/r6.rs:2', 'compiler/src/ingest/r6.rs:3'],
        })

    def test_duplicate_archive_readers_count_production_rechecks(self):
        self.write_guardrail_sources(self.out)
        root = self.out / 'compiler/src'
        (root / 'ingest/printed').mkdir(parents=True, exist_ok=True)
        (root / 'ingest/mod.rs').write_text(
            'fn read() { Schema5Record::read(raw, cut)?.into_card_record(); }\n'
            'fn source() { decode(r.source.get(), "source"); }\n')
        (root / 'ingest/r6.rs').write_text(
            'fn integrity() { sha256(source.get().as_bytes()); }\n'
            '#[cfg(test)]\nmod tests { fn helper() { decode(row.source.get(), "source"); } }\n')
        (root / 'ingest/printed/mod.rs').write_text(
            'struct LegacyResult {}\n'
            'fn verify() { decode(result.get(), "P2"); }\n')
        (root / 'bulk.rs').write_text('struct SourceBytes {}\n')
        (root / 'coverage.rs').write_text('fn assess() { singleton.validate(); }\n')
        (self.out / 'contracts/src/bulk_catalog.rs').write_text(
            'fn verify() { validate_index(&manifest, catalog.catalog(), index); }\n'
            'fn standalone() { validate_index(&manifest, catalog, index); }\n')
        self.assertEqual(guardrails(self.out)['compiler_duplicate_archive_reader_sites'], {
            'count': 9,
            'sites': ['compiler/src/bulk.rs:1', 'compiler/src/coverage.rs:1']
                     + ['compiler/src/ingest/mod.rs:1'] * 2
                     + ['compiler/src/ingest/mod.rs:2', 'compiler/src/ingest/printed/mod.rs:1',
                        'compiler/src/ingest/printed/mod.rs:2', 'compiler/src/ingest/r6.rs:1',
                        'contracts/src/bulk_catalog.rs:1'],
        })

    def test_json_lowering_guardrail_counts_reads_and_shapes_outside_tests(self):
        self.write_guardrail_sources(self.out)
        verbs = self.out / 'compiler/src/rules/verbs'
        verbs.mkdir(parents=True, exist_ok=True)
        (verbs / 'antecedent.rs').write_text(
            'fn names() { serde_json::to_value(instruction); }\n'
            '// serde_json::to_value(instruction);\n')
        (verbs / 'discard.rs').write_text('fn lower() { serde_json::json!({"cls": "card"}); }\n')
        (verbs / 'destroy.rs').write_text(
            'fn lower() { json!({"damageHistory": {}}); }\n'
            '#[cfg(test)]\nmod tests { fn example() { json!(null); } }\n')
        self.assertEqual(guardrails(self.out)['compiler_json_lowering_sites'], {
            'count': 3,
            'sites': [f'compiler/src/rules/verbs/{file}.rs:1'
                      for file in ('antecedent', 'destroy', 'discard')],
        })

    def test_raw_control_peel_guardrail_counts_field_accesses_and_counted_hooks(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        composer = compose.with_suffix('.rs')
        control = compose / 'control.rs'
        composer.write_text('fn decode(v: &Value) { control::counted_instruction(v); }\n')
        control.write_text('fn peel(v: &Value) { v["steps"]["optional"]; v.get("condition"); }\n'
                           '// v["steps"]\n'
                           'fn typed(s: &Sentence) { s.condition; s.unread(&["who"]); }\n'
                           'fn erase(core: &mut Map<String, Value>) {\n'
                           '    for field in ["condition", "conditionKind"] {\n'
                           '        core.remove(field);\n'
                           '    }\n'
                           '}\n'
                           '#[cfg(test)]\nmod tests { fn fixture() { row["steps"]; } }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_control_peel_sites'], {
            'count': 5,
            'sites': (['compiler/src/compose.rs:1']
                      + ['compiler/src/compose/control.rs:1'] * 3
                      + ['compiler/src/compose/control.rs:6']),
        })
        composer.write_text('fn decode(v: &Value) { decode_typed(v); }\n')
        control.write_text('fn peel(s: &Sentence) { s.condition; }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_control_peel_sites'], {'count': 0, 'sites': []})

    def test_live_control_peel_has_no_raw_fields(self):
        # This guardrail reads only compiler sources, so mask just those (as
        # guardrails() does) instead of every crate; the full scan took ~4 s.
        crates = Path(__file__).resolve().parents[1] / 'packages/game-engine/crates'
        sources, literals = {}, {}
        for path in sorted(crates.glob('compiler/src/**/*.rs')):
            name = path.relative_to(crates).as_posix()
            sources[name], literals[name], _ = rust_source(path.read_bytes().decode())
        self.assertIn('compiler/src/compose/control.rs', sources)
        self.assertEqual(compiler_raw_control_peel_sites(sources, literals), {'count': 0, 'sites': []})

    def test_raw_restriction_guardrail_counts_raw_reads_shapes_and_printed_words(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        restrictions = compose / 'activation_restrictions.rs'
        mana = compose / 'conditional_mana.rs'
        restrictions.write_text('fn lower(v: &Value) { v["who"]; let v = archived(c); json!({"a": 1}); }\n'
                                'fn words(p: &mut Printed) { printed.expect("if "); "if "; }\n'
                                '#[cfg(test)]\nmod tests { fn fixture() { row["who"]; json!(1); } }\n')
        mana.write_text('fn lower(p: &str) { let mut printed = Printed(p); printed.expect("{T}: Add ").map_err(e); }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_restriction_sites'], {
            'count': 6,
            'sites': ['compiler/src/compose/activation_restrictions.rs:1'] * 3
                     + ['compiler/src/compose/activation_restrictions.rs:2']
                     + ['compiler/src/compose/conditional_mana.rs:1'] * 2,
        })
        restrictions.write_text('fn lower(c: &ast::Condition) { typed(c); "if "; }\n')
        mana.unlink()
        self.assertEqual(guardrails(self.out)['compiler_raw_restriction_sites'], {'count': 0, 'sites': []})

    def test_raw_trigger_guardrail_counts_raw_reads_shapes_and_the_comparison_adapter(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        compose.mkdir(parents=True, exist_ok=True)
        events = compose / 'events.rs'
        control = compose / 'control.rs'
        events.write_text('fn decode(raw: &serde_json::Value) { from_value(raw); }\n'
                          'fn pattern(t: &Trigger) { archived(&t.what) == json!({"ref": "self"}); w["count"]; }\n'
                          'fn condition(c: &Value) { control::comparison(&c["comparison"]); c.get("who"); }\n'
                          '#[cfg(test)]\nmod tests { fn fixture() { row["who"]; json!(1); } }\n')
        control.write_text('pub(super) fn comparison(comparison: &Value) -> R { typed(comparison) }\n'
                           'fn compare_fixed(c: &ast::Comparison) -> R { c.op }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_trigger_sites'], {
            'count': 7,
            'sites': ['compiler/src/compose/control.rs:1']
                     + ['compiler/src/compose/events.rs:2'] * 3 + ['compiler/src/compose/events.rs:3'] * 3,
        })
        events.write_text('fn pattern(t: &Trigger) { match t { T::Dies(d) => d.what } }\n')
        control.write_text('fn compare_fixed(c: &ast::Comparison) -> R { c.op }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_trigger_sites'], {'count': 0, 'sites': []})

    def test_trigger_mirror_guardrail_counts_narrowing_mirror_types_and_trigger_reencodings(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        (src / 'compose').mkdir(parents=True, exist_ok=True)
        (src / 'rules').mkdir(parents=True, exist_ok=True)
        (src / 'ingest').mkdir(parents=True, exist_ok=True)
        events = src / 'compose/events.rs'
        triggers = src / 'rules/triggers.rs'
        events.write_text('fn p(t: &T) { narrow_trigger::<TriggerObject>(&t.what); }\n'
                          '#[cfg(test)]\nmod tests { fn f() { narrow_trigger::<SourceAttacker>(x); } }\n')
        triggers.write_text('fn narrow_trigger() { archived(v) }\nfn c(w: &SourceTypeFilter) {}\n')
        (src / 'ingest/mirror.rs').write_text('enum TriggerObject {} fn archived() {}\n')
        (src / 'operands.rs').write_text('fn d(w: &SourceDamageObject) { archived(w) }\n')
        self.assertEqual(guardrails(self.out)['compiler_trigger_mirror_sites'], {
            'count': 6,
            'sites': ['compiler/src/compose/events.rs:1'] * 2 + ['compiler/src/operands.rs:1']
                     + ['compiler/src/rules/triggers.rs:1'] * 2 + ['compiler/src/rules/triggers.rs:2'],
        })
        events.write_text('fn p(t: &T) { lower_event_filter(&t.what); }\n')
        triggers.write_text('fn c(w: &ast::ObjectFilter) {}\n')
        (src / 'operands.rs').write_text('fn d(w: &ast::ObjectRef) {}\n')
        self.assertEqual(guardrails(self.out)['compiler_trigger_mirror_sites'], {'count': 0, 'sites': []})

    def test_step_mirror_guardrail_counts_narrow_mirror_types_and_duration_reencodings(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        (src / 'rules/verbs').mkdir(parents=True, exist_ok=True)
        (src / 'ingest').mkdir(parents=True, exist_ok=True)
        verbs = src / 'rules/verbs/mod.rs'
        verbs.write_text('fn narrow<T>() {}\nfn t() -> SourceDuration { narrow(d) }\n'
                         '#[cfg(test)]\nmod tests { fn f(c: &SourceCounter) {} }\n')
        (src / 'ingest/mirror.rs').write_text('enum SourceMana {} fn narrow() {}\n')
        (src / 'operands.rs').write_text('fn d(c: &CounterTarget) { typed::<ast::Duration>(c) }\nfn narrowed() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_step_mirror_sites'], {
            'count': 5,
            'sites': ['compiler/src/operands.rs:1'] * 2 + ['compiler/src/rules/verbs/mod.rs:1']
                     + ['compiler/src/rules/verbs/mod.rs:2'] * 2,
        })
        verbs.write_text('fn t(d: &ast::Duration) {}\n')
        (src / 'operands.rs').write_text('fn d(c: &ast::ObjectRef) {}\n')
        self.assertEqual(guardrails(self.out)['compiler_step_mirror_sites'], {'count': 0, 'sites': []})

    def test_cost_mirror_guardrail_counts_mirror_mentions_and_raw_cost_reads(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        for directory in ('compose/costs', 'rules', 'ingest'):
            (src / directory).mkdir(parents=True, exist_ok=True)
        costs = src / 'compose/costs.rs'
        activations = src / 'rules/activations.rs'
        costs.write_text('fn t(c: &SourceCost) { what["ref"] == json!("this") }\n'
                         '#[cfg(test)]\nmod tests { fn f() { json!({}); } }\n')
        (src / 'compose/costs/chosen.rs').write_text('fn l(w: &V) { w.as_object(); }\n')
        activations.write_text('fn fixed_amount(v: &V) { typed(v) }\nfn rider() { json!([]) }\n'
                               'pub(crate) fn lower_remove_counter_cost() { from_value(c) }\n')
        (src / 'ingest/mirror.rs').write_text('enum SourceCost {} fn f() { json!(1) }\n')
        self.assertEqual(guardrails(self.out)['compiler_cost_mirror_sites'], {
            'count': 6,
            'sites': ['compiler/src/compose/costs.rs:1'] * 3 + ['compiler/src/compose/costs/chosen.rs:1',
                      'compiler/src/rules/activations.rs:1', 'compiler/src/rules/activations.rs:3'],
        })
        costs.write_text('fn t(c: &ast::Cost) {}\n')
        (src / 'compose/costs/chosen.rs').write_text('fn l(w: &ast::ObjectRef) {}\n')
        activations.write_text('fn rider() { json!([]) }\n')
        self.assertEqual(guardrails(self.out)['compiler_cost_mirror_sites'], {'count': 0, 'sites': []})

    def test_keyword_mirror_guardrail_counts_mirror_mentions_and_raw_keyword_reads(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        for directory in ('compose', 'ingest'):
            (src / directory).mkdir(parents=True, exist_ok=True)
        keywords = src / 'compose/keywords.rs'
        printed = src / 'compose/printed_keywords.rs'
        composer = src / 'compose.rs'
        keywords.write_text('fn a(k: &SourceKeyword) { *k.filter == json!({}) }\n'
                            'fn l(source: &V) { source["keywords"].as_array(); card.subtypes == ["Vehicle"] }\n'
                            '#[cfg(test)]\nmod tests { fn f() { json!({}); } }\n')
        printed.write_text('fn p(k: &ast::KeywordInstance) { archived(&k.from)["scope"] }\n')
        composer.write_text('fn b() { keywords::split_ward(raw); }\n')
        (src / 'ingest/mirror.rs').write_text('struct SourceKeyword {} fn f() { json!(1) }\n')
        self.assertEqual(guardrails(self.out)['compiler_keyword_mirror_sites'], {
            'count': 4,
            'sites': ['compiler/src/compose.rs:1', 'compiler/src/compose/keywords.rs:1',
                      'compiler/src/compose/keywords.rs:1', 'compiler/src/compose/printed_keywords.rs:1'],
        })
        keywords.write_text('fn a(k: &ast::KeywordInstance) {}\nfn l(source: &V) { source["keywords"].as_array(); }\n')
        printed.write_text('fn p(k: &ast::KeywordInstance) {}\n')
        composer.write_text('fn b() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_keyword_mirror_sites'], {'count': 0, 'sites': []})

    def test_raw_source_proof_guardrail_counts_raw_source_and_face_reads(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        (src / 'compose').mkdir(parents=True, exist_ok=True)
        composer = src / 'compose.rs'
        keywords = src / 'compose/keywords.rs'
        control = src / 'compose/control.rs'
        composer.write_text('fn compose(card: &C) {\n'
                            '    let p: Value = decode(face.abilities.get(), "a")?; null_field(&p, "a");\n'
                            '    if face.abilities.get().contains("x") {}\n'
                            '    keywords::printed(&card.shape, &k);\n'
                            '    let t: Vec<ast::Ability> = decode(result.abilities.get(), "a")?;\n'
                            '}\n'
                            'fn printed_lines(r: &R) { let o: Vec<Value> = decode(r.abilities.get(), "a")?; }\n'
                            '#[cfg(test)]\nmod tests { fn f() { decode(x.abilities.get(), "a"); } }\n')
        keywords.write_text('fn l(source: &Value) { source["keywords"].as_array(); }\n')
        control.write_text("struct Site<'a> { printed: &'a Value }\nfn c(v: &Value) { v.pointer(p); }\n")
        self.assertEqual(guardrails(self.out)['compiler_raw_source_proof_sites'], {
            'count': 6,
            'sites': ['compiler/src/compose.rs:3', 'compiler/src/compose.rs:4', 'compiler/src/compose.rs:5',
                      'compiler/src/compose/control.rs:1', 'compiler/src/compose/control.rs:2',
                      'compiler/src/compose/keywords.rs:1'],
        })
        composer.write_text('fn compose(card: &C) {\n'
                            '    let p: Value = decode(face.abilities.get(), "a")?; null_field(&p, "a");\n}\n'
                            'fn printed_lines(r: &R) { let o: Vec<Value> = decode(r.abilities.get(), "a")?; }\n')
        keywords.write_text('fn l(source: &ingest::Source) { source.keywords(); }\n')
        control.write_text("struct Site<'a> { typed: &'a ast::Ability }\n")
        self.assertEqual(guardrails(self.out)['compiler_raw_source_proof_sites'], {'count': 0, 'sites': []})

    def test_production_json_guardrail_counts_values_macros_and_conversions(self):
        self.write_guardrail_sources(self.out)
        src = self.out / 'compiler/src'
        for directory in (src / 'compose', src / 'ingest', src / 'tests'):
            directory.mkdir(parents=True, exist_ok=True)
        lib = src / 'lib.rs'
        operands = src / 'operands.rs'
        lib.write_text((lib.read_text() if lib.exists() else '') + 'mod operands;\n#[cfg(test)]\nmod tests;\n#[cfg(test)]\n#[path = "x_tests.rs"]\nmod x;\n')
        operands.write_text('use serde_json::Value;\n'
                            'fn kind(k: &str) -> Option<K> { serde_json::from_value(json!(k)).ok() }\n'
                            'struct S { v: Value }\n'
                            'fn null_field(v: &serde_json::Value) {}\n'
                            '#[cfg(test)]\nuse serde_json::Map;\n'
                            '#[cfg(test)]\nmod t { fn f() -> serde_json::Value { json!(1) } }\n')
        (src / 'tests/mod.rs').write_text('mod deep;\nfn f() { serde_json::json!(1); }\n')
        (src / 'tests/deep.rs').write_text('fn f() -> serde_json::Value { todo!() }\n')
        (src / 'x_tests.rs').write_text('fn f() -> serde_json::Value { todo!() }\n')
        (src / 'ingest/mod.rs').write_text('fn read(r: &RawValue) -> serde_json::Value { todo!() }\n')
        (src / 'compose.rs').write_text(
            'fn compose(face: &F) {\n'
            '    let printed: serde_json::Value = decode(face.abilities.get(), "a")?;\n'
            '    null_field(&printed, "a");\n'
            '    let other: serde_json::Value = decode(face.abilities.get(), "a")?;\n}\n'
            'fn printed_lines(r: &R) { let o: Vec<serde_json::Value> = decode(r.abilities.get(), "a")?; }\n')
        self.assertEqual(guardrails(self.out)['compiler_production_json_sites'], {
            'count': 3,
            'sites': ['compiler/src/compose.rs:4', 'compiler/src/operands.rs:2', 'compiler/src/operands.rs:3'],
        })
        operands.write_text('fn kind(k: &str) -> Option<K> { spelled(k) }\n'
                            'fn null_field(v: &serde_json::Value) {}\n')
        (src / 'compose.rs').write_text(
            'fn compose(face: &F) {\n'
            '    let printed: serde_json::Value = decode(face.abilities.get(), "a")?;\n'
            '    null_field(&printed, "a");\n}\n')
        self.assertEqual(guardrails(self.out)['compiler_production_json_sites'], {'count': 0, 'sites': []})

    def test_raw_reveal_prefix_guardrail_counts_module_paths_raw_readers_and_reencodings(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose'
        verbs = self.out / 'compiler/src/rules/verbs'
        ingest = self.out / 'compiler/src/ingest'
        for directory in (compose, verbs, ingest):
            directory.mkdir(parents=True, exist_ok=True)
        composer = compose.with_suffix('.rs')
        resolution = self.out / 'compiler/src/resolution.rs'
        reveal = verbs / 'reveal.rs'
        composer.write_text('mod revealed;\nfn route() { revealed::lower(); }\n'
                            '// the revealed card\n')
        resolution.write_text('fn skip() { super::compose::revealed::local_reference(); }\n')
        (compose / 'old.rs').write_text('fn candidate(e: &[Value]) -> bool { e[0] == "library-cards" }\n'
                                        'fn other(e: &Value) -> bool { e == "draw" }\n')
        reveal.write_text('fn shown(s: &[ast::Effect]) { if let [ast::Effect::Reveal(r)] = s {\n'
                          '    archived(&r.who); ObjectRef::LibraryCards; } }\nfn search() { archived(&x); }\n'
                          'fn found(s: &[ast::Effect]) { if let [ast::Effect::Reveal(r)] = s { archived(&r.who); } }\n')
        (compose / 'block_account.rs').write_text('fn account(v: &Value) { "library-cards"; }\n')
        (ingest / 'mirror.rs').write_text('fn mirror(v: &Value) { "library-cards"; revealed::x(); }\n')
        found = guardrails(self.out)['compiler_raw_reveal_prefix_sites']
        self.assertEqual(found['sites'], ['compiler/src/compose.rs:1', 'compiler/src/compose.rs:2',
                                          'compiler/src/compose/old.rs:1', 'compiler/src/resolution.rs:1',
                                          'compiler/src/rules/verbs/reveal.rs:2'])
        composer.write_text('fn route() { reveal::block(); }\n')
        resolution.unlink()
        (compose / 'old.rs').unlink()
        reveal.write_text('fn shown(s: &[ast::Effect]) { if let [ast::Effect::Reveal(r)] = s { own(&r.who); } }\n')
        self.assertEqual(guardrails(self.out)['compiler_raw_reveal_prefix_sites'], {'count': 0, 'sites': []})

    def test_closed_object_sets_count_variants_and_reader_paths(self):
        self.write_guardrail_sources(self.out)
        operands = self.out / 'compiler/src/operands.rs'
        query = self.out / 'core/src/query.rs'
        sets = self.out / 'contracts/src/sets.rs'
        sets.write_text('pub enum ObjectSet { Creatures, ControllerPermanents }\n')
        operands.write_text('fn lower_reviewed_set() {}\n')
        query.write_text('fn matches_object_set() {}\n// fn matches_object_set() {}\n')
        self.assertEqual(guardrails(self.out)['closed_object_sets'], {'count': 4, 'names': [
            'ObjectSet::ControllerPermanents', 'ObjectSet::Creatures', 'lower_reviewed_set', 'matches_object_set',
        ]})
        sets.unlink()
        operands.write_text('fn lower_board_set() {}\n')
        query.write_text('fn matches_zone_pred() {}\n')
        self.assertEqual(guardrails(self.out)['closed_object_sets'], {'count': 0, 'names': []})

    def test_split_destruction_route_counts_executor_and_proposal_sites(self):
        self.write_guardrail_sources(self.out)
        removal = self.out / 'core/src/removal.rs'
        removal.write_text('fn kernel_destroy_target() { ProposedEvent::DestroyCreature {}; }\n'
                           'enum LocalProposal { DestroyCreature {}, DestroyPermanent {} }\n'
                           '// ProposedEvent::DestroyCreature {}\n')
        self.assertEqual(guardrails(self.out)['split_destruction_route'], {'count': 2, 'sites': [
            'core/src/removal.rs:1', 'core/src/removal.rs:2',
        ]})
        removal.write_text('fn destroy_set() { ProposedEvent::DestroyPermanent {}; }\n')
        self.assertEqual(guardrails(self.out)['split_destruction_route'], {'count': 0, 'sites': []})

    def test_compiler_source_action_sites_count_registry_references_outside_tests(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose.rs'
        compose.write_text('mod source_action;\nmod source_authority;\n'
                           'fn f() { source_authority::select(card); }\n')
        tests = self.out / 'compiler/src/compose/tests.rs'
        tests.parent.mkdir(parents=True, exist_ok=True)
        tests.write_text('fn t() { source_action::draw(); }\n')
        self.assertEqual(guardrails(self.out)['compiler_source_action_sites'], {'count': 3, 'sites': [
            'compiler/src/compose.rs:1', 'compiler/src/compose.rs:2', 'compiler/src/compose.rs:3',
        ]})
        compose.write_text('mod source_search;\nfn f() { block_account::account(card); }\n')
        self.assertEqual(guardrails(self.out)['compiler_source_action_sites'], {'count': 0, 'sites': []})

    def test_compiler_source_search_sites_count_module_trace_and_exemption_outside_tests(self):
        self.write_guardrail_sources(self.out)
        compose = self.out / 'compiler/src/compose.rs'
        resolution = self.out / 'compiler/src/resolution.rs'
        trace = self.out / 'compiler/src/reference_trace.rs'
        compose.write_text('mod source_search;\nfn f() { let s = source_search::discover(a); }\n'
                           'fn g() { resolution.source_blocks(s); }\n// the source of a search\n')
        resolution.write_text('fn source_blocks(&mut self) {}\n')
        trace.write_text('struct SourceChoice;\nstruct SourceSelection;\nfn record_source() {}\n')
        tests = self.out / 'compiler/src/compose/tests.rs'
        tests.parent.mkdir(parents=True, exist_ok=True)
        tests.write_text('fn t() { source_search::parse(); }\n')
        self.assertEqual(guardrails(self.out)['compiler_source_search_sites']['sites'], [
            'compiler/src/compose.rs:1', 'compiler/src/compose.rs:2', 'compiler/src/compose.rs:3',
            'compiler/src/reference_trace.rs:1', 'compiler/src/reference_trace.rs:2',
            'compiler/src/reference_trace.rs:3', 'compiler/src/resolution.rs:1',
        ])
        compose.write_text('fn f() { library::search(cx, steps); }\n')
        resolution.unlink()
        trace.write_text('fn record() {}\n')
        self.assertEqual(guardrails(self.out)['compiler_source_search_sites'], {'count': 0, 'sites': []})

    def test_dead_status_proposal_sites_count_tags_and_handlers(self):
        self.write_guardrail_sources(self.out)
        events = self.out / 'core/src/engine/event.rs'
        events.write_text('enum ProposedEvent { PhaseOutTarget {}, PhaseOutControlled {}, FreezeLifeUntilNextTurn {} }\n'
                          'fn apply() { match proposal { ProposedEvent::PhaseOutTarget {} => {} } }\n'
                          '// ProposedEvent::PhaseOutControlled {}\n')
        self.assertEqual(guardrails(self.out)['dead_status_proposal_sites'], {'count': 2, 'sites': [
            'core/src/engine/event.rs:1', 'core/src/engine/event.rs:2',
        ]})
        events.write_text('fn apply() { phase_in_for_next_untap(); }\n')
        self.assertEqual(guardrails(self.out)['dead_status_proposal_sites'], {'count': 0, 'sites': []})

    def test_split_token_creation_route_counts_recipe_and_copy_proposals(self):
        self.write_guardrail_sources(self.out)
        tokens = self.out / 'core/src/engine/tokens.rs'
        tokens.write_text('enum LocalProposal { CreateCreatureTokens {}, CreatePredefinedTokens {}, CreateTokenCopy {} }\n'
                          'fn create() { ProposedEvent::CreatePredefinedTokens {}; }\n'
                          '// ProposedEvent::CreateTokenCopy {}\n')
        self.assertEqual(guardrails(self.out)['split_token_creation_route'], {'count': 2, 'sites': [
            'core/src/engine/tokens.rs:1', 'core/src/engine/tokens.rs:2',
        ]})
        tokens.write_text('enum LocalProposal { CreateTokens {} }\n')
        self.assertEqual(guardrails(self.out)['split_token_creation_route'], {'count': 0, 'sites': []})

    def test_split_tap_status_route_counts_singleton_executor_and_call(self):
        self.write_guardrail_sources(self.out)
        tap = self.out / 'core/src/engine/tap.rs'
        tap.write_text('fn kernel_tap_one() {}\n'
                       'fn procedure() { self.kernel_tap_one(); }\n'
                       '// kernel_tap_one\n')
        self.assertEqual(guardrails(self.out)['split_tap_status_route'], {'count': 2, 'sites': [
            'core/src/engine/tap.rs:1', 'core/src/engine/tap.rs:2',
        ]})
        tap.write_text('fn procedure() { self.kernel_tap_objects(); }\n')
        self.assertEqual(guardrails(self.out)['split_tap_status_route'], {'count': 0, 'sites': []})

    def test_dead_life_freeze_state_sites_counts_state_and_capability(self):
        self.write_guardrail_sources(self.out)
        view = self.out / 'view/src/visible.rs'
        view.parent.mkdir(parents=True, exist_ok=True)
        view.write_text('struct Player { life_frozen_until_next_turn: bool }\n'
                        '// life_frozen_until_next_turn\n')
        contracts = self.out / 'contracts/src/capability.rs'
        contracts.write_text('enum Capability { ControllerLifeFreezeV1 }\n')
        self.assertEqual(guardrails(self.out)['dead_life_freeze_state_sites'], {'count': 2, 'sites': [
            'contracts/src/capability.rs:1', 'view/src/visible.rs:1',
        ]})
        view.write_text('struct Player { life: Quantity }\n')
        contracts.write_text('enum Capability { TrampleV1 }\n')
        self.assertEqual(guardrails(self.out)['dead_life_freeze_state_sites'], {'count': 0, 'sites': []})

    def test_entry_and_payment_proposal_sites_count_only_retired_variants(self):
        self.write_guardrail_sources(self.out)
        events = self.out / 'core/src/engine/event.rs'
        events.write_text('enum ProposedEvent { EnterTapped {}, EnterAttached {}, PayMana {} }\n'
                          'fn apply() { ProposedEvent::EnterAttached {}; }\n'
                          '// ProposedEvent::PayMana {}\n')
        metrics = guardrails(self.out)
        self.assertEqual(metrics['split_entry_proposal_sites'], {'count': 2, 'sites': [
            'core/src/engine/event.rs:1', 'core/src/engine/event.rs:2',
        ]})
        self.assertEqual(metrics['unselected_mana_payment_proposal_sites'], {'count': 1, 'sites': [
            'core/src/engine/event.rs:1',
        ]})
        events.write_text('enum ProposedEvent { Move {}, PayManaSelected {} }\n')
        metrics = guardrails(self.out)
        self.assertEqual(metrics['split_entry_proposal_sites'], {'count': 0, 'sites': []})
        self.assertEqual(metrics['unselected_mana_payment_proposal_sites'], {'count': 0, 'sites': []})

    def test_dead_instruction_contracts_count_operands_and_known_recognizers(self):
        self.write_guardrail_sources(self.out)
        contracts = self.out / 'contracts/src'
        operands = contracts / 'operands.rs'
        operands.write_text('pub enum TargetAmount {}\n// enum TargetAttribute {}\n'
                            'pub enum SetExpr {}\nfn candidate() {}\n')
        impulse = contracts / 'impulse_play.rs'
        impulse.write_text('pub enum PlayWindow {}\npub fn candidate() {}\n')
        report = guardrails(self.out)['dead_instruction_contracts']
        self.assertEqual(report, {'count': 3, 'names': ['PlayWindow', 'TargetAmount', 'impulse_play::candidate']})
        operands.write_text('pub enum SetExpr {}\nfn candidate() {}\n')
        impulse.unlink()
        self.assertEqual(guardrails(self.out)['dead_instruction_contracts'], {'count': 0, 'names': []})

    def test_dead_carrier_guardrails_cover_native_and_visible_declarations(self):
        self.write_guardrail_sources(self.out)
        engine = self.out / 'core/src/engine'
        (engine / 'effects.rs').write_text(
            'enum ResolvedEffectKind { ExileDamaged { targets: Vec<ObjectId> }, PumpSet }\n')
        (self.out / 'view/src/effects.rs').write_text(
            'visible_effects! { ExileDamaged(handle) { origin: Origin }, PumpSet(handle) {} }\n')
        events = engine / 'api/event_vocabulary.rs'
        events.parent.mkdir()
        events.write_text('enum Event { PlayersLost { losses: Vec<PlayerId> }, PlayerDeparted }\n')
        report = guardrails(self.out)
        self.assertEqual(report['dead_effect_carriers'], {
            'count': 2, 'names': ['ResolvedEffectKind::ExileDamaged', 'VisibleEffect::ExileDamaged'],
        })
        self.assertEqual(report['redundant_loss_trace_records'], {
            'count': 1, 'names': ['Event::PlayersLost'],
        })

    def test_closed_group_reference_guardrail_counts_source_lines(self):
        self.write_guardrail_sources(self.out)
        path = self.out / 'contracts/src/kir/groups.rs'
        verbs = self.out / 'contracts/src/kir/verbs.rs'
        verbs.write_text(verbs.read_text().replace('enum Node { Seq, StormCopy }', ''))
        path.write_text('enum Node { TapTargets, RemoveTargets }\n// TappedReturnPayment\n')
        self.assertEqual(guardrails(self.out)['closed_group_node_references'],
                         {'count': 1, 'sites': ['contracts/src/kir/groups.rs:1']})
        path.write_text('enum Node { Seq }')
        self.assertEqual(guardrails(self.out)['closed_group_node_references'],
                         {'count': 0, 'sites': []})

    def test_closed_vocabulary_and_direct_kernel_route_counts(self):
        self.write_guardrail_sources(self.out)
        nodes = self.out / 'contracts/src/kir/nodes.rs'
        verbs = self.out / 'contracts/src/kir/verbs.rs'
        verbs.write_text(verbs.read_text().replace('enum Payment { Mana }', ''))
        nodes.write_text('''
            enum Cond { OpponentControlsMore { kind: CardKind }, Exists { set: SetExpr } }
            enum Payment { Sacrifice {}, DiscardArtifact {} }
        ''')
        dispatch = self.out / 'core/src/engine/kir/mod.rs'
        dispatch.write_text('''
            fn execute_kernel() {
                node.verb(); node.optional_target_destroy();
                // node.target_destroy();
            }
        ''')
        report = guardrails(self.out)
        self.assertEqual(report['closed_kir_vocabulary'], {
            'count': 2, 'names': ['Cond::OpponentControlsMore', 'Payment::DiscardArtifact'],
        })
        self.assertEqual(report['direct_kernel_routes'], {
            'count': 1, 'recognizers': ['optional_target_destroy'],
        })
        dispatch.write_text('fn execute_kernel() { node.verb(); }')
        nodes.write_text('enum Payment { Mana }')
        report = guardrails(self.out)
        self.assertEqual(report['closed_kir_vocabulary']['count'], 0)
        self.assertEqual(report['direct_kernel_routes']['count'], 0)

    def test_builtin_permits_require_a_rule_and_rationale_on_the_variant(self):
        self.write_guardrail_sources(self.out)
        path = self.out / 'contracts/src/kir/verbs.rs'
        source = path.read_text().replace('enum BuiltinId { Proliferate }', '''
            enum BuiltinId {
                /// CR 701.34a.
                Proliferate,
                /*
                /// Non-decomposable (CR 702.85a): Decoy in a block comment.
                */
                Cascade,
                /// Non-decomposable (CR 702.75a):
                Hideaway,
                /// Non-decomposable (CR 100.2a): Fixture explanation.
                Declared,
            }
        ''')
        path.write_text(source)
        self.assertEqual(guardrails(self.out)['undeclared_or_decomposable_builtins'],
                         {'count': 3, 'names': ['Cascade', 'Hideaway', 'Proliferate']})

    def test_binder_guardrails_count_retired_fields_on_the_measured_archive(self):
        archive = self.out / 'archive.jsonl'
        rows = [{'oracleIdentity': 'old', 'binding': {}, 'resolutionSha256': 'hash'}, {'oracleIdentity': 'r7'}]
        archive.write_text(''.join(json.dumps(row) + '\n' for row in [{}, *rows]))
        self.assertEqual(binder_guardrails(archive), {'binder_fields': {'count': 2, 'names': ['binding', 'resolutionSha256']}})
        archive.write_text(''.join(json.dumps(row) + '\n' for row in [{}, rows[1]]))
        self.assertEqual(binder_guardrails(archive), {'binder_fields': {'count': 0, 'names': []}})

    def test_guardrails_rejects_missing_kernel_source(self):
        self.write_guardrail_sources(self.out)
        (self.out / 'core/src/engine/kir/mod.rs').unlink()
        with self.assertRaisesRegex(ValueError, 'routing ladder source is missing: core/src/engine/kir/mod.rs'):
            guardrails(self.out)

    def test_guardrails_rejects_missing_dispatcher(self):
        self.write_guardrail_sources(self.out)
        (self.out / 'core/src/engine/kir/mod.rs').write_text('fn another_dispatcher() {}')
        with self.assertRaisesRegex(ValueError, 'routing ladder dispatcher execute_kernel is missing'):
            guardrails(self.out)

    def test_guardrails_rejects_missing_instruction_impl(self):
        self.write_guardrail_sources(self.out)
        path = self.out / 'contracts/src/lib.rs'
        path.write_text(path.read_text().replace('impl Instruction', 'impl AnotherType'))
        with self.assertRaisesRegex(ValueError, 'routing ladder recognizer declaration impl Instruction is missing'):
            guardrails(self.out)

    def test_guardrails_counts_zero_when_dispatcher_has_no_legacy_routes(self):
        self.write_guardrail_sources(self.out)
        (self.out / 'core/src/engine/kir/mod.rs').write_text('fn execute_kernel() {}')
        self.assertEqual(guardrails(self.out)['routing_ladder_pairs'], {'count': 0, 'pairs': []})


    def test_retired_cut_guardrail_counts_code_registry_and_fixtures(self):
        crates = self.out / 'engine/crates'
        self.write_guardrail_sources(crates)
        archives = crates / 'contracts/src/archives.rs'
        archives.write_text('enum ArchiveCut { R4, R5, R6, R7 }\n'
                            'fn f(c: ArchiveCut) { matches!(c, ArchiveCut::R4); } // ArchiveCut::R4\n'
                            'const S: &str = "ArchiveCut::R4";\n')
        witness = crates / 'compiler/tests/witness.rs'
        witness.parent.mkdir(parents=True)
        witness.write_text('const RAW: &str = include_str!("phase1-r6/example.json");\n'
                           'fn check() { use_manifest(R5_MANIFEST); frozen::read_r6(RAW); }\n')
        fixtures = crates.parent / 'tests/fixtures'
        fixtures.mkdir(parents=True)
        (fixtures / 'accepted-archives.json').write_text(json.dumps(
            [{'cut': 'r4', 'manifest_file': 'archive-manifest-phase1-r4.json'},
             {'cut': 'r5', 'manifest_file': 'archive-manifest-phase1-r5.json'}]))
        (fixtures / 'phase1-r5').mkdir()
        for name in ('archive-manifest-phase1-r4.json', 'archive-manifest-phase1-r5.json', 'phase1-r5/r4-library.json'):
            (fixtures / name).write_text('{}')
        (fixtures / 'catalogs').mkdir()
        catalog = fixtures / 'catalogs/witness-r5.json'
        catalog.write_text('{"records":["../phase1-r5/library.json"]}')
        self.assertEqual(guardrails(crates)['retired_cut_references']['names'], [
            'compiler/tests/witness.rs:R5_MANIFEST', 'compiler/tests/witness.rs:frozen::read_r6',
            'compiler/tests/witness.rs:phase1-r6/example.json',
            'contracts/src/archives.rs:ArchiveCut::R4',
            'contracts/src/archives.rs:enum ArchiveCut::R4',
            'contracts/src/archives.rs:enum ArchiveCut::R5',
            'contracts/src/archives.rs:enum ArchiveCut::R6',
            'accepted-archives.json:archive-manifest-phase1-r4.json',
            'accepted-archives.json:archive-manifest-phase1-r5.json',
            'archive-manifest-phase1-r4.json', 'archive-manifest-phase1-r5.json', 'phase1-r5/r4-library.json',
            'catalogs/witness-r5.json', 'catalogs/witness-r5.json:phase1-r5/library.json'])
        archives.write_text('enum ArchiveCut { R7 }\n')
        witness.unlink()
        catalog.unlink()
        (fixtures / 'accepted-archives.json').write_text('[]')
        for name in ('archive-manifest-phase1-r4.json', 'archive-manifest-phase1-r5.json', 'phase1-r5/r4-library.json'):
            (fixtures / name).unlink()
        self.assertEqual(guardrails(crates)['retired_cut_references'], {'count': 0, 'names': []})

    def test_retired_cut_guardrail_counts_legacy_routes_at_current_boundaries(self):
        crates = self.out / 'engine/crates'
        self.write_guardrail_sources(crates)
        files = {
            'compiler/src/lib.rs':
                'fn witness() { CardInput::fixture(raw, checked); }\n'
                'pub fn compile() { ArchiveEvidence::verify_fixture(archive, raw); '
                'CardInput::frozen_fixture(raw, checked); lower_frozen_fixture(archive, raw); }\n',
            'compiler/src/ingest/r6.rs':
                'struct Schema5Record { binding: Option<()> }\n',
            'compiler/src/frozen.rs':
                'fn read() { match cut { ArchiveCut::R5 => read_r5() } }\n',
            'contracts/src/archives.rs':
                'fn baseline() { let old = ArchiveCut::R6; }\n'
                'fn validate_header() { let old = ["legacy", "bindingSummary"]; }\n',
            'sim/src/main.rs':
                'fn replay() { mtg_compiler::catalog::embedded_catalog(name); }\n',
        }
        for path, code in files.items():
            file = crates / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(code)
        self.assertEqual(guardrails(crates)['retired_cut_references'], {
            'count': 9,
            'names': ['compiler/src/frozen.rs:ArchiveCut::R5',
                      'compiler/src/frozen.rs:read_r5',
                      'contracts/src/archives.rs:ArchiveCut::R6',
                      'compiler/src/lib.rs:compile:ArchiveEvidence::verify_fixture',
                      'compiler/src/lib.rs:compile:CardInput::frozen_fixture',
                      'compiler/src/lib.rs:compile:lower_frozen_fixture',
                      'sim/src/main.rs:embedded_catalog',
                      'compiler/src/ingest/r6.rs:Schema5Record::binding',
                      'contracts/src/archives.rs:validate_header:bindingSummary'],
        })

    def test_old_cut_guardrail_counts_whole_archive_bypasses_fence_routes_and_r5_defaults(self):
        crates = self.out / 'repo/packages/game-engine/crates'
        self.write_guardrail_sources(crates)
        files = {
            'compiler/src/bulk.rs':
                'fn intake() { let a = accepted_manifest(h); ArchiveEvidence::new(a, 0); }\n'
                '#[cfg(test)]\nmod tests { fn t() { accepted_manifest(h); ArchiveCut::R5; } }\n',
            'compiler/src/coverage.rs':
                'fn rows() { if archive.is_schema5 { CardInput::R5 { raw } } }\n',
            'compiler/src/compile.rs': 'fn read() { let a = current_manifest(h); }\n',
            'compiler/src/ingest/r6.rs':
                'fn current_manifest(h: &str) { accepted_manifest(h) }\n'
                'impl<\'a> CurrentEvidence<\'a> { fn new() { frozen_schema5_reader(cut) } }\n'
                'impl ArchiveEvidence<\'_> { fn new() { frozen_schema5_reader(cut) } }\n',
            'compiler/examples/composition_gaps.rs': 'fn main() { frozen::read_r6(row); }\n',
        }
        for path, code in files.items():
            file = crates / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(code)
        scripts = self.out / 'repo/scripts'
        scripts.mkdir()
        (scripts / 'stage.py').write_text('p.add_argument("--archive", default=shared("oracle-ast-phase1-r5.jsonl"))\n'
                                          'reserved = ["oracle-ast-phase1-r5.jsonl"]\n')
        (scripts / 'play.sh').write_text('archive=$(shared oracle-ast-phase1-r5.jsonl)\n')
        (scripts / 'test-stage.py').write_text('DEFAULT = "oracle-ast-phase1-r5.jsonl"\n')
        self.assertEqual(guardrails(crates)['old_cut_whole_archive_sites'], {
            'count': 8,
            'names': ['compiler/src/bulk.rs:accepted_manifest', 'compiler/src/bulk.rs:ArchiveEvidence',
                      'compiler/src/coverage.rs:is_schema5', 'compiler/src/coverage.rs:CardInput::R5',
                      'compiler/examples/composition_gaps.rs:frozen::read_r6',
                      'compiler/src/ingest/r6.rs:CurrentEvidence:frozen_schema5_reader',
                      'scripts/play.sh:1', 'scripts/stage.py:1'],
        })


if __name__ == '__main__':
    unittest.main()
