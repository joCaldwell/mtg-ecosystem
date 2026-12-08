import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('cached', Path(__file__).with_name('check-cached.py'))
cached = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cached)


class CachedGuardTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.cache = Path(self.temp.name) / 'cache'
        self.input = Path(self.temp.name) / 'input'
        self.checks = []
        # Each test sets the switch itself, whatever the gate running it set.
        environment = patch.dict(os.environ)
        environment.start()
        self.addCleanup(environment.stop)
        os.environ.pop('MTG_ENGINE_GATE_NO_CACHE', None)

    def guard(self, check):
        def run():
            self.checks.append(self.input.read_text())
            return check()
        return patch.dict(cached.GUARDS, {'probe': (lambda: (['tool 1'], [self.input]), run)})

    def test_edit_during_the_check_records_no_pass(self):
        self.input.write_text('failing state')

        def fix_lands_mid_check():
            self.input.write_text('fixed state')
            return 0
        with self.guard(fix_lands_mid_check):
            self.assertEqual(cached.main('probe', self.cache), 0)
        self.assertFalse((self.cache / 'probe.json').exists())
        self.input.write_text('failing state')
        with self.guard(lambda: 1):
            self.assertEqual(cached.main('probe', self.cache), 1, 'the reverted failing state is checked again')
        self.assertEqual(self.checks, ['failing state', 'failing state'])

    def test_stable_pass_is_reused_and_failure_never_recorded(self):
        self.input.write_text('state')
        with self.guard(lambda: 1):
            self.assertEqual(cached.main('probe', self.cache), 1)
        with self.guard(lambda: 0):
            self.assertEqual(cached.main('probe', self.cache), 0)
            self.assertEqual(cached.main('probe', self.cache), 0)
        self.assertEqual(len(self.checks), 2)
        self.input.write_text('edited state')
        with self.guard(lambda: 0):
            self.assertEqual(cached.main('probe', self.cache), 0)
        self.assertEqual(len(self.checks), 3)

    def test_no_cache_switch_always_checks_and_never_reads_or_writes_a_record(self):
        self.input.write_text('state')
        record = self.cache / 'probe.json'
        with self.guard(lambda: 0):
            self.assertEqual(cached.main('probe', self.cache), 0)
            os.environ['MTG_ENGINE_GATE_NO_CACHE'] = '0'
            self.assertEqual(cached.main('probe', self.cache), 0)
            self.assertEqual(len(self.checks), 1, 'only 1 disables reuse')
            os.environ['MTG_ENGINE_GATE_NO_CACHE'] = '1'
            self.assertEqual(cached.main('probe', self.cache), 0)
            self.assertEqual(len(self.checks), 2, 'a matching record is not reused')
            record.unlink()
            self.assertEqual(cached.main('probe', self.cache), 0)
        self.assertEqual(len(self.checks), 3)
        self.assertFalse(record.exists(), 'a pass is not recorded')

if __name__ == '__main__':
    unittest.main()
