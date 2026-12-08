"""Check R7 staging orchestration without running a whole-archive compiler."""
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("stage", Path(__file__).with_name("stage-deck.py"))
stage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stage)


class StageDeckTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.archive = self.root / "nearby-archive.jsonl"
        self.archive.write_bytes(b"archive bytes")
        self.sim = self.root / "sim"
        self.sim.write_text("producer")
        self.deck = {"name": "Test Deck", "cards": [
            {"oracle_id": "leader", "quantity": 1, "is_commander": True},
            {"oracle_id": "forest", "quantity": 99, "is_commander": False},
        ]}

    def test_frozen_inputs_relocate_paths_and_keep_pins(self):
        source = self.root / "source"
        source.mkdir()
        for name in ("oracle.json", "paper.json", "header.json"):
            (source / name).write_text(name)
        manifest = source / "inputs.json"
        original = {
            "archive": {"file": "pinned-r7.jsonl", "bytes": self.archive.stat().st_size, "sha256": "archive-pin"},
            "oracle": {"path": "oracle.json", "sha256": "oracle-pin"},
            "paperEvidence": {"path": "paper.json", "sha256": "paper-pin"},
            "r6": {"archiveManifest": "header.json", "printed": "printed-pins"},
        }
        stage.write(manifest, original)
        scratch = self.root / "compile"
        scratch.mkdir()
        with patch.object(stage, "current_compile_inputs", return_value=manifest), \
                patch.object(stage, "input_path", side_effect=lambda name: source / name):
            inputs, cache = stage.frozen_inputs(scratch, self.archive)
        relocated = stage.read(inputs)
        self.assertEqual(relocated["archive"], original["archive"])
        self.assertEqual((cache / relocated["archive"]["file"]).read_bytes(), self.archive.read_bytes())
        for role in ("oracle", "paperEvidence"):
            self.assertEqual(relocated[role]["sha256"], original[role]["sha256"])
            self.assertEqual((scratch / relocated[role]["path"]).resolve(), source / original[role]["path"])
        self.assertEqual((scratch / relocated["r6"]["archiveManifest"]).resolve(), source / "header.json")
        self.assertEqual(relocated["r6"]["printed"], "printed-pins")
        self.assertEqual(stage.read(manifest), original)

    def test_stage_delegates_to_frozen_compile_and_native_pod_admission(self):
        calls = []
        output = self.root / "out"
        self.deck.update(id=11, category="precon", commanders=["Leader"])
        self.deck["cards"][0]["name"] = "Leader"
        self.deck["cards"][1]["name"] = None
        expected = [
            {"oracle_id": "leader", "quantity": 1, "role": "commander"},
            {"oracle_id": "forest", "quantity": 99, "role": "main"},
        ]

        def native(binary, *args, capture_stderr=False):
            self.assertEqual(binary, self.sim)
            calls.append(args)
            if args[:2] == ("catalog", "compile"):
                self.assertFalse(capture_stderr)
                self.assertEqual(args[2:7], ("--inputs", self.archive, "--cache", self.root, "--out"))
                args[7].mkdir()
                stage.write(args[7] / "index.json", {"rows": [{"oracle_id": "leader", "facts": {"name": "Leader"}}]})
                return {"compile_manifest_sha256": "compile-pin",
                        "compile_manifest": {"files": {"manifest.json": {"sha256": "pin"}}}}
            self.assertEqual(args[:2], ("pod-match", "--bulk-artifact"))
            self.assertTrue(capture_stderr)
            self.assertEqual(args[3:6], ("--manifest-sha", "pin", "--pod-decks"))
            self.assertEqual(stage.read(args[6]), {"decks": [expected] * 4})
            self.assertEqual(args[7:], ("admit", "commander-deck-test-deck-v1"))
            self.assertFalse(output.exists())
            return {"bulk_manifest_sha256": "pin", "admission_digest": "admitted"}

        with patch.object(stage, "frozen_inputs", return_value=(self.archive, self.root)), patch.object(stage, "native", native):
            self.assertEqual(stage.stage(self.sim, output, self.deck, self.archive), "commander-deck-test-deck-v1")
        self.assertEqual(len(calls), 2)
        self.assertTrue((output / "bulk").is_dir())
        self.assertFalse(output.with_suffix(".gaps.json").exists())
        producer = stage.read(output / "producer.json")
        self.assertEqual(producer["compile_manifest_sha256"], "compile-pin")
        self.assertEqual(producer["admission"]["admission_digest"], "admitted")

    def test_failed_admission_does_not_publish_output(self):
        report = {"compile_manifest": {"files": {"manifest.json": {"sha256": "pin"}}}}
        output = self.root / "out"
        with patch.object(stage, "frozen_inputs", return_value=(self.archive, self.root)), patch.object(
            stage, "native", side_effect=[report, subprocess.CalledProcessError(1, ["pod-match"])]
        ):
            with self.assertRaises(subprocess.CalledProcessError):
                stage.stage(self.sim, output, self.deck, self.archive)
        self.assertFalse(output.exists())
        self.assertFalse(output.with_suffix(".gaps.json").exists())

    def test_output_is_new_and_published_without_replacement(self):
        dangling = self.root / "dangling"
        dangling.symlink_to(self.root / "missing")
        existing = self.root / "existing"
        existing.mkdir()
        for path in (dangling, existing):
            with self.subTest(path.name), self.assertRaisesRegex(ValueError, "already exists"):
                stage.new_output(path)
        staged = self.root / "staged"
        staged.mkdir()
        with self.assertRaises(FileExistsError):
            stage.publish(staged, existing)
        self.assertTrue(staged.is_dir())
        stage.publish(staged, self.root / "published")
        self.assertTrue((self.root / "published").is_dir() and not staged.exists())


if __name__ == "__main__":
    unittest.main()
