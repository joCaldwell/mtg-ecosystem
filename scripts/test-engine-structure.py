import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('structure', Path(__file__).with_name('engine-structure-check.py'))
structure = importlib.util.module_from_spec(spec)
spec.loader.exec_module(structure)


class StructureTests(unittest.TestCase):
    def test_decision_validators_are_independent_of_descriptive_reason(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            directory = root / structure.CRATES / 'core/src/engine/api/decision'
            directory.mkdir(parents=True)
            source = directory / 'check.rs'
            for expression in ('match decision.reason { _ => true }',
                               'matches!(reason, Some(_))',
                               'matches!(&decision.reason, Reason::Discard)',
                               'use super::Reason as Context;'):
                with self.subTest(expression=expression):
                    source.write_text(expression)
                    self.assertEqual(len(structure.decision_validator_errors(root)), 1)
            source.write_text('// Reason::Discard\nmatch shape { _ => "decision.reason" }')
            (directory / 'project.rs').write_text('match decision.reason { _ => true }')
            self.assertEqual(structure.decision_validator_errors(root), [])
            selected = directory / 'selected.rs'
            selected.write_text('fn validate_pending() { match decision.reason { _ => () } }')
            self.assertEqual(structure.decision_validator_errors(root), [
                f'{selected.relative_to(root)}: decision validation may only depend on Shape'
            ])

    def test_mana_advice_only_uses_permitted_inputs_and_stays_outside_rules(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            core = root / structure.CRATES / 'core/src'
            engine = core / 'engine'
            engine.mkdir(parents=True)
            (core / 'lib.rs').write_text('pub mod mana_advice;')
            planner = core / 'mana_advice.rs'
            planner.write_text('use crate::query; use mtg_view::PermittedView;')
            source = engine / 'payments.rs'
            source.write_text('// crate::mana_advice::plan_for(...)')
            self.assertEqual(structure.mana_advice_errors(root), [])

            for expression in (
                'use crate::mana_advice;',
                'use crate::{query, mana_advice as planner};',
                'fn make_plan() { crate::mana_advice::plan_for(); }',
                'pub use crate::mana_advice::plan_for;',
            ):
                with self.subTest(expression=expression):
                    source.write_text(expression)
                    self.assertEqual(structure.mana_advice_errors(root), [
                        f'{source.relative_to(root)}: core rules cannot depend on mana advice'
                    ])
            source.unlink()
            for expression in ('use crate::engine::RulesTxn;', 'use super::Game;'):
                with self.subTest(expression=expression):
                    planner.write_text(expression)
                    self.assertEqual(structure.mana_advice_errors(root), [
                        f'{planner.relative_to(root)}: mana advice may only use permitted inputs and public queries'
                    ])
            planner.write_text('mod live;')
            live = core / 'mana_advice/live.rs'
            live.parent.mkdir()
            live.write_text('use super::{Planner, Work}; pub(super) fn helper() {}')
            self.assertEqual(structure.mana_advice_errors(root), [])
            nested = core / 'mana_advice/live/plan.rs'
            nested.parent.mkdir()
            nested.write_text('use super::Payment; use crate::mana_advice::Work; pub(super) fn plan() {}')
            self.assertEqual(structure.mana_advice_errors(root), [])
            for expression in ('use super::super::Game;', 'use crate::engine::RulesTxn;'):
                with self.subTest(expression=expression):
                    nested.write_text(expression)
                    self.assertEqual(structure.mana_advice_errors(root), [
                        f'{nested.relative_to(root)}: mana advice may only use permitted inputs and public queries'
                    ])
            nested.unlink()
            live.write_text('use super::{Planner, super::Game};')
            self.assertEqual(structure.mana_advice_errors(root), [
                f'{live.relative_to(root)}: mana advice may only use permitted inputs and public queries'
            ])

    def test_generated_and_binary_outputs_but_not_large_source_fixtures(self):
        self.assertIsNotNone(structure.artifact_reason('generated/run.json', 4, b'{}'))
        self.assertIsNotNone(structure.artifact_reason('saved/engine', 100, b'\x7fELF'))
        self.assertIsNotNone(structure.artifact_reason('generated/corpus.ndjson', 2**22, b'{}'))
        self.assertIsNone(structure.artifact_reason('tests/fixtures/source.json', 2**25, b'{}'))
        self.assertIsNone(structure.artifact_reason('src/engine.rs', 2**22, b'// source'))

    def test_sdk_build_outputs_are_never_tracked(self):
        self.assertIsNone(structure.artifact_reason('packages/game-server/sdk/schema/protocol.schema.json', 2**20, b'{}'))
        for path in ('packages/game-server/sdk/dist/browser.js',
                     'packages/game-server/sdk/dist/types/generated/validators.d.ts',
                     'packages/game-server/sdk/generated/validators.js',
                     'packages/game/generated/other.json',
                     'generated/foo.json', 'packages/multiverse/dist/app.js'):
            with self.subTest(path=path):
                self.assertEqual('generated/cache directory', structure.artifact_reason(path, 2, b'{}'))
        for prefix in (b'\x7fELF', b'\x00asm', b'SQLite format 3\x00'):
            with self.subTest(prefix=prefix):
                self.assertEqual('native/Wasm executable or SQLite database',
                                 structure.artifact_reason('packages/game/web/asset.bin', len(prefix), prefix))

    def test_only_env_ffi_can_relax_unsafe(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = root / structure.CRATES / 'env'
            (env / 'src').mkdir(parents=True)
            (root / 'Cargo.toml').write_text(f'[workspace]\nmembers=["{structure.CRATES}/env"]\n'
                                              '[workspace.lints.rust]\nunsafe_code="forbid"\n')
            (env / 'Cargo.toml').write_text('[lints.rust]\nunsafe_code="deny"\n')
            (env / 'src/ffi.rs').write_text('#[allow(unsafe_code)] fn ok() {}')
            self.assertEqual(structure.unsafe_errors(root), [])
            (env / 'src/lib.rs').write_text('#![allow(dead_code, unsafe_code)]')
            self.assertIn('confined', structure.unsafe_errors(root)[0])

    def test_testkit_is_confined_to_test_crates(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            crates = {'core': 'mtg-core', 'sim': 'mtg-sim', 'witness': 'mtg-witness'}
            (root / 'Cargo.toml').write_text('[workspace]\nmembers = [' + ', '.join(
                f'"{structure.CRATES}/{d}"' for d in crates) + ']\n')
            for directory, name in crates.items():
                (root / structure.CRATES / directory).mkdir(parents=True)
            def write(directory, body):
                (root / structure.CRATES / directory / 'Cargo.toml').write_text(
                    f'[package]\nname="{crates[directory]}"\n' + body)
            write('core', '[features]\ntestkit = []\n')
            write('witness', '[dependencies]\nmtg-core = {path="../core", features=["testkit"]}\n'
                  '[dev-dependencies]\nmtg-sim = {path="../sim", features=["testkit"]}\n')
            write('sim', '[dependencies]\nmtg-core = {path="../core"}\n[features]\ntestkit = ["mtg-core/testkit"]\n')
            self.assertEqual([], structure.testkit_errors(root))
            write('core', '[features]\ntestkit = []\n[dev-dependencies]\nmtg-sim = {path="../sim", features=["testkit"]}\n')
            self.assertIn('enables mtg-sim/testkit', structure.testkit_errors(root)[0])
            write('core', '[features]\ntestkit = []\n')
            write('sim', '[dev-dependencies]\ncore = {package="mtg-core", path="../core", features=["testkit"]}\n')
            self.assertIn('enables mtg-core/testkit', structure.testkit_errors(root)[0])
            write('sim', "[target.'cfg(unix)'.dependencies]\nmtg-witness = {path=\"../witness\"}\n")
            self.assertIn('dev-only mtg-witness', structure.testkit_errors(root)[0])
            write('sim', '[dependencies]\nmtg-core = {path="../core"}\n[features]\nx = ["mtg-core/testkit"]\n')
            self.assertIn('feature x enables', structure.testkit_errors(root)[0])
            write('sim', '[dependencies]\nmtg-core = {path="../core"}\n')
            write('core', '[features]\ndefault = ["testkit"]\ntestkit = []\n')
            self.assertIn('never be a default feature', structure.testkit_errors(root)[0])
            write('core', '[features]\ntestkit = []\n')
            write('sim', '[features]\ndefault = ["testkit"]\ntestkit = []\n')
            self.assertIn('never be a default feature', structure.testkit_errors(root)[0])

    def test_integration_topology_and_public_authority(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            core = root / structure.CRATES / 'core/tests'
            for path in (core / 'rules', core / 'recovery',
                         root / structure.CRATES / 'witness/tests/cards', root / 'packages/game-server/tests/host'):
                path.mkdir(parents=True)
                (path / 'main.rs').touch()
            sim = root / structure.CRATES / 'sim/src'
            sim.mkdir(parents=True)
            (sim / 'lib.rs').write_text(''.join(f'pub mod {m};\n' for m in ('policy', 'pods', 'analytics', 'play', 'mana_spend', 'search')))
            (sim / 'main.rs').touch()
            self.assertEqual(structure.topology_errors(root), [])
            (core / 'rules/adversarial.rs').write_text('use mtg_core::testkit::*;')
            (core / 'extra.rs').touch()
            (sim / 'lib.rs').write_text((sim / 'lib.rs').read_text().replace('pub mod pods;', 'mod pods;'))
            self.assertEqual(len(structure.topology_errors(root)), 3)

    def test_test_named_modules_must_be_cfg_test(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / structure.CRATES / 'x/src'
            src.mkdir(parents=True)
            (src / 'lib.rs').write_text('mod a_tests;\n#[cfg(test)]\nmod b_tests;\n#[path = "c_tests.rs"]\nmod c;\n'
                                        '#[cfg(all(test, feature = "x"))]\nmod d_tests;\nmod prod;\n'
                                        '#[cfg(feature = "testkit")]\npub mod testkit;\n')
            (src / 'b_tests.rs').write_text('mod nested_tests;\n')
            (src / 'prod.rs').write_text('#[cfg(test)]\nmod testkit;\n')
            errors = structure.test_module_errors(root)
            self.assertEqual(3, len(errors))
            self.assertIn('a_tests.rs', errors[0])
            self.assertIn('c_tests.rs', errors[1])
            self.assertIn('testkit module must be', errors[2])

if __name__ == '__main__':
    unittest.main()
