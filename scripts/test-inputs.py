"""Exercise frozen input import and cache recreation without the external corpus."""
import hashlib
import json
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

    def test_materialize_refuses_a_conflicting_file_or_symlink(self):
        source = self.root / self.name
        source.write_bytes(self.payload)
        inputs.import_pin(self.name, source, link=True)
        cache = self.root / 'generated'
        cache.mkdir()
        destination = cache / self.name
        destination.symlink_to(source)
        with self.assertRaisesRegex(ValueError, 'expected a regular file'):
            inputs.materialize([], cache)
        destination.unlink()
        destination.write_bytes(b'conflicting data!!')
        with self.assertRaises(ValueError):
            inputs.materialize([], cache)
        self.assertEqual(destination.read_bytes(), b'conflicting data!!')


class FixturePinsTests(unittest.TestCase):
    def test_registered_compile_locations_and_content_match_store_pins(self):
        pins = inputs.locked_inputs()
        for manifest in inputs.FIXTURES.glob('compile-inputs-*.json'):
            with self.subTest(manifest=manifest.name):
                data = json.loads(manifest.read_bytes())
                archive = data['archive']
                pinned = pins[archive['file']]
                self.assertEqual((pinned.sha256, pinned.size), (archive['sha256'], archive['bytes']))
                for role in ('oracle', 'paperEvidence'):
                    fixture = data[role]
                    path = (manifest.parent / fixture['path']).resolve()
                    pinned = pins[path.name]
                    self.assertEqual(inputs.MATERIALIZED / path.name, path)
                    self.assertEqual((pinned.sha256, pinned.size), (fixture['sha256'], fixture['bytes']))
                locations = data.get('r6', {})
                for key in ('legacyArchive', 'rulesPath'):
                    if key in locations:
                        path = (manifest.parent / locations[key]).resolve()
                        self.assertEqual(inputs.MATERIALIZED / path.name, path)
                        self.assertIn(path.name, pins)
                if 'rulesPath' in locations:
                    self.assertEqual(pins[Path(locations['rulesPath']).name].sha256, data['rules']['sha256'])


if __name__ == '__main__':
    unittest.main()
