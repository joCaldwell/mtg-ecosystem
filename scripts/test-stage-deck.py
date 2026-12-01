"""Check R7 staging orchestration without running a whole-archive compiler."""
from contextlib import redirect_stderr
import importlib.util
from io import StringIO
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

    def test_slug_and_named_selection(self):
        decks = self.root / "decks.json"
        stage.write(decks, {"decks": [{"id": 11, "name": "Jo's Cascade"}, {"id": 3, "name": "Other"}]})
        for name in ["Jo's Cascade", "jo-s-cascade", "11"]:
            args = type("Args", (), {"decklist": None, "decks": decks, "deck": name})()
            self.assertEqual(stage.select_deck(args)["id"], 11)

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

    def test_cli_rejects_bad_commander_fields_before_staging(self):
        output = self.root / "staged" / "out"
        decklist = self.root / "deck.json"
        leader = {"oracle_id": "leader", "quantity": 1}
        cases = [
            ({**leader, "isCommander": True}, r"cards\[0\] has unknown key 'isCommander'"),
            (leader, r"cards\[0\] requires a boolean 'is_commander'"),
            ({**leader, "is_commander": 1}, r"cards\[0\] requires a boolean 'is_commander'"),
            ({**leader, "is_commander": False}, "decklist has no commander"),
        ]
        for card, error in cases:
            stage.write(decklist, {**self.deck, "cards": [card, self.deck["cards"][1]]})
            with self.subTest(card=card), patch.object(stage, "native") as native:
                with self.assertRaisesRegex(SystemExit, error):
                    stage.main([str(self.sim), str(output), "--decklist", str(decklist), "--archive", str(self.archive)])
                native.assert_not_called()
                self.assertFalse(output.parent.exists())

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

    def test_cli_admission_failure_keeps_located_gaps_and_no_stage(self):
        output = self.root / "out"
        decklist = self.root / "deck.json"
        stage.write(decklist, self.deck)
        outcomes = [
            {"oracle_id": "rejected-by-reader", "phase": "read", "status": "unparsed",
             "reason_code": "archive_parse_failed", "location": "/faces/0/result", "archive_line": 10, "source_index": 9},
            {"oracle_id": "7b42e6a0-f577-4237-a7b0-3d163de0176d", "phase": "lower", "status": "unsupported",
             "reason_code": "operand:unknown", "location": "faces[0].blocks[1]", "archive_line": 11, "source_index": 10},
        ]
        issues = [
            {"oracle_id": row["oracle_id"], "role": "main", "quantity": 1,
             "issues": [{"code": code, "reason_code": row["reason_code"]}]}
            for row, code in zip(outcomes, ("unparsed", "compiler_unsupported"), strict=True)
        ]
        issues.append({"oracle_id": "c2a7b458-d1f7-4c23-9e12-af1d0222df2e", "role": "main", "quantity": 1,
                       "issues": [{"code": "archive_missing"}]})
        issues.append({"oracle_id": "invalid\u200b", "role": "main", "quantity": 1,
                       "issues": [{"code": "invalid_oracle_id"}]})
        # An overlong ID's first 36 characters can coincide with a real row.
        issues.append({"oracle_id": outcomes[1]["oracle_id"], "role": "main", "quantity": 1,
                       "issues": [{"code": "invalid_oracle_id"}]})
        inspection = {"deck_issues": ["invalid_deck_size"], "card_gaps": issues,
                      "total_slots": 5, "compiled_slots": 1}
        refusal = {"reason": "deck_gaps", "decks": [inspection] * 4}
        # Rust's main escapes the serialized error as a debug string.
        wrapped = json.dumps(json.dumps(refusal, ensure_ascii=False), ensure_ascii=False)
        native_stderr = ('Error: ' + wrapped.replace('\u200b', r'\u{200b}') + '\n').encode()
        expected_gaps = [
            {**issue, "outcome": outcome}
            for issue, outcome in zip(issues, [*outcomes, None, None, None], strict=True)
        ]
        expected = {**refusal, "deck": self.deck["name"], "bulk_manifest_sha256": "pin",
                    "decks": [{**inspection, "card_gaps": expected_gaps}] * 4}
        scratches = []

        def run(command, *, check, stdout, stderr=None):
            self.assertTrue(check)
            self.assertEqual(stdout, subprocess.PIPE)
            if command[1:3] == ["catalog", "compile"]:
                self.assertIsNone(stderr)
                bundle = command[-1]
                scratches.append(bundle.parent.parent)
                bundle.mkdir()
                with (bundle / "outcomes.jsonl").open("w") as stream:
                    for row in [{**outcomes[0], "oracle_id": "unrelated"}, *outcomes]:
                        stream.write(json.dumps(row) + "\n")
                receipt = {"compile_manifest": {"files": {"manifest.json": {"sha256": "pin"}}}}
                return subprocess.CompletedProcess(command, 0, stdout=json.dumps(receipt).encode())
            self.assertEqual(command[1:3], ["pod-match", "--bulk-artifact"])
            self.assertEqual(stderr, subprocess.PIPE)
            raise subprocess.CalledProcessError(1, command, stderr=native_stderr)

        first = output.with_suffix(".gaps.json")
        for retry in (False, True):
            stderr = StringIO()
            with self.subTest(retry=retry), patch.object(stage, "frozen_inputs", return_value=(self.archive, self.root)), \
                    patch.object(stage.subprocess, "run", side_effect=run) as native, redirect_stderr(stderr):
                with self.assertRaisesRegex(SystemExit, "returned non-zero exit status 1"):
                    stage.main([str(self.sim), str(output), "--decklist", str(decklist), "--archive", str(self.archive)])
                self.assertEqual(native.call_count, 2)
                self.assertFalse(output.exists())
                self.assertFalse(scratches[-1].exists())
                path = output.with_name(f"{output.name}.{scratches[-1].name}.gaps.json") if retry else first
                self.assertIn(str(path), stderr.getvalue())
                self.assertIn("Error: ", stderr.getvalue())
                self.assertEqual(stage.read(path), expected)
                if retry:
                    self.assertEqual(first.read_bytes(), first_bytes)
                else:
                    first_bytes = first.read_bytes()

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
