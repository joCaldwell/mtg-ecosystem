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

from rework_sweep_diagnostics import other_class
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
        (receipts / 'blockers.tsv').write_text('oracle_id\tcommander_legal\tkind\tface\tblock\tcode\tdepth\tafter_removing\tprimary\n')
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
        with (patch.object(sweep, 'load_pools', return_value=pools),
              redirect_stdout(StringIO()), redirect_stderr(StringIO())):
            self.assertEqual(sweep.main(args), 2)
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
        provenance = self.out / 'provenance.json'
        provenance.write_text('{"definitions":[]}')
        index = self.out / 'index.json'
        sweep.write_json(index, {'rows': [
            {'oracle_id': 'card', 'status': sweep.SUPPORTED, 'reason_code': None,
             'facts': {'commander_legality': 'legal'}},
        ]})
        manifest = self.out / 'manifest.json'
        sweep.write_json(manifest, {
            'archive_sha256': 'archive-pin', 'catalog_digest': 'digest', 'producer_build_id': 'producer',
            **{path.stem: {'sha256': sweep.sha256(path), 'bytes': path.stat().st_size}
               for path in (catalog, index, provenance)},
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
                enum EventPattern { Cast }
                enum Payment { Mana }
                enum Amount { Fixed }
                enum SetExpr { Members }
                enum Ref { Source }
                enum Cond { Always }
                enum Until { EndOfTurn }
                enum InstallableRule { Static }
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
        sources['contracts/src/builders.rs'] = 'fn draw() -> Verb { Verb::Draw { amount: 1 } }'
        self.assertEqual(single_producer_kir_variants(sources, groups), {})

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

    def test_closed_vocabulary_and_direct_kernel_route_counts(self):
        self.write_guardrail_sources(self.out)
        nodes = self.out / 'contracts/src/kir/nodes.rs'
        verbs = self.out / 'contracts/src/kir/verbs.rs'
        verbs.write_text(verbs.read_text().replace('enum Payment { Mana }', '').replace('enum Cond { Always }', ''))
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
        nodes.write_text('enum Payment { Mana } enum Cond { Always }')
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
