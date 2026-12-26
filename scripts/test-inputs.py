"""Exercise frozen input import, cache recreation, and lockfile archive lookup."""
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

import inputs


class InputStoreTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.payload = b'frozen input bytes'
        self.name = 'archive.jsonl'
        self.pin = inputs.Pin(hashlib.sha256(self.payload).hexdigest(), len(self.payload), Path(self.name))
        store = patch.dict(os.environ, MTG_INPUT_STORE=str(self.root / 'store'))
        store.start()
        self.addCleanup(store.stop)
        lock = patch.object(inputs, 'locked_inputs', return_value={self.name: self.pin})
        lock.start()
        self.addCleanup(lock.stop)

    def test_admit_exact_bytes_and_rebuild_cache(self):
        source = self.root / self.name
        source.write_bytes(b'x' * len(self.payload))
        with self.assertRaisesRegex(ValueError, 'SHA-256 mismatch'):
            inputs.import_pin(self.name, source)
        source.write_bytes(self.payload)
        inputs.import_pin(self.name, source)
        pinned = inputs.input_path(self.name)
        self.assertFalse(pinned.samefile(source))
        source.unlink()

        cache = self.root / 'generated' / 'inputs'
        inputs.materialize([], cache)
        self.assertTrue((cache / self.name).samefile(pinned))
        shutil.rmtree(cache.parent)
        inputs.verify_file(pinned, self.pin)
        inputs.materialize([], cache)
        self.assertEqual((cache / self.name).read_bytes(), self.payload)


class LockfileArchiveTests(unittest.TestCase):
    def test_lockfile_pins_unique_oracle_paper_rules_and_archive(self):
        self.assertTrue(inputs.locked_by_prefix('oracle-source-', '.json'))
        self.assertTrue(inputs.locked_by_prefix('paper-printing-evidence-', '.json'))
        self.assertTrue(inputs.locked_by_prefix('ComprehensiveRules-', '.txt'))
        self.assertTrue(inputs.current_archive_name().startswith('oracle-ast-'))


if __name__ == '__main__':
    unittest.main()
