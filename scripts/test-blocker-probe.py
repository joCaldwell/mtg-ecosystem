"""Check blocker labelling and comparison on coverage fixtures, without the compiler."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("probe", Path(__file__).with_name("blocker-probe.py"))
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)
COLUMNS = "\t".join(probe.blocker_labels.COLUMNS)


class BlockerProbeTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.table = probe.Table()

    def run_label(self, name, blockers):
        """Label a coverage directory of (oracle_id, code, depth) block blockers."""
        coverage = self.root / name / "coverage"
        coverage.mkdir(parents=True)
        (coverage / "summary.json").write_text(json.dumps({"archive_sha256": "x", "commander_legal": 3}))
        (coverage / "records.tsv").write_text("oracle_id\tname\tstatus\treason\n" + "".join(
            f"{card}\t{card.title()}\tunsupported\t-\n" for card in "abc"))
        (coverage / "blockers.tsv").write_text(COLUMNS + "\n" + "".join(
            f"{card}\ttrue\tblock\t0\t0\t{code}\t{depth}\t{'/effects/1' if depth else ''}\tfalse\n"
            for card, code, depth in blockers))
        probe.label(coverage, self.root / name, self.table, None)
        return probe.read_jsonl(self.root / name / "blockers.jsonl")[1]

    def test_unknown_codes_are_unlabelled_and_deeper_reference_codes_are_suspect(self):
        self.assertIsNone(self.table.code("composition:invalid_source_ast_provenance"))
        rows = self.run_label("one", [("a", "verb:simultaneous:unlowered", 0), ("a", "brand:new", 0),
                                      ("a", "account:account_pronoun_ambiguous", 1)])
        flags = {b["code"]: (b["concept"], b["suspect_artifact"]) for b in rows[0]["blockers"]}
        self.assertEqual(flags["brand:new"], ("unlabelled", False))
        self.assertTrue(flags["account:account_pronoun_ambiguous"][1])
        self.assertIn("| C20 |", (self.root / "one/summary.md").read_text())

    def test_compare_counts_removed_and_added_instances(self):
        self.run_label("old", [("a", "verb:simultaneous:unlowered", 0), ("a", "brand:new", 0),
                               ("b", "operand:token:copy_of", 0)])
        self.run_label("new", [("a", "brand:new", 0), ("c", "verb:simultaneous:unlowered", 0)])
        report = probe.compare(self.root / "old/blockers.jsonl", self.root / "new/blockers.jsonl", self.table)
        self.assertIn("| Blocked legal cards | 2 | 2 |", report)
        self.assertIn("- C25 `operand:token:copy_of` ×1", report)
        self.assertNotIn("brand:new", report)


if __name__ == "__main__":
    unittest.main()
