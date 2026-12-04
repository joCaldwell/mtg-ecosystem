"""Check blocker labelling and comparison without running the compiler probe."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("probe", Path(__file__).with_name("blocker-probe.py"))
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)


def record(oracle_id, codes=(), grammar=(), deeper=()):
    blockers = [{"layer": "lowering", "code": code, "depth": 0} for code in codes]
    blockers += [{"layer": "resolver-account", "code": code, "depth": 1, "after_removing": "/effects/1"}
                 for code in deeper]
    return {"oracle_id": oracle_id, "name": oracle_id.title(), "status": "blocked" if blockers or grammar else "lowers",
            "grammar": [{"face": 0, "line": 0, "text": text, "error": error} for text, error in grammar],
            "card": [], "bindings": [],
            "blocks": [{"face": 0, "line": 1, "text": "Printed line.", "blockers": blockers}] if blockers else []}


class BlockerProbeTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.table = probe.Table()

    def write(self, name, records):
        path = self.root / f"{name}.jsonl"
        path.write_text("\n".join(json.dumps(r) for r in [{"archive_sha256": "x"}, *records]) + "\n")
        return path

    def test_table_titles_every_concept_it_names(self):
        self.assertIn("C29", self.table.mechanics)
        self.assertEqual(self.table.code("account:account_pronoun_ambiguous"), "C01")
        self.assertEqual(self.table.code("account:account_vocabulary_effect_roll_dice"), "C30")
        self.assertEqual(self.table.code("verb:put-counters:counter_kind"), "C15")

    def test_unknown_codes_are_unlabelled_and_artifacts_are_excluded(self):
        self.assertEqual(self.table.code("brand:new_code_nobody_labelled"), "unlabelled")
        self.assertIsNone(self.table.code("composition:invalid_source_ast_provenance"))

    def test_grammar_lines_use_error_then_text(self):
        self.assertEqual(self.table.grammar("Whenever a spell deals damage", "expected 'enters'/'leaves'"), "C14")
        self.assertEqual(self.table.grammar("Roll a six-sided die.", "x"), "C30")
        self.assertEqual(self.table.grammar("Zzz.", "x"), "C33")

    def test_deeper_reference_codes_are_suspect_and_not_counted(self):
        rows = probe.label(self.write("raw", [record("a", ["verb:simultaneous:unlowered"],
                                                     deeper=["account:account_pronoun_ambiguous"])]),
                           self.root / "out", self.table, None)
        flags = {b["code"]: b["suspect_artifact"] for b in rows[0]["blockers"]}
        self.assertEqual(flags, {"verb:simultaneous:unlowered": False, "account:account_pronoun_ambiguous": True})
        self.assertIn("| C20 |", (self.root / "out/summary.md").read_text())

    def test_compare_counts_removed_and_added_instances(self):
        old = probe.label(self.write("old", [record("a", ["verb:simultaneous:unlowered", "brand:new"]),
                                             record("b", ["operand:token:copy_of"])]),
                          self.root / "old", self.table, None)
        new = probe.label(self.write("new", [record("a", ["brand:new"]), record("b"),
                                             record("c", grammar=[("Zzz.", "x")])]),
                          self.root / "new", self.table, None)
        self.assertEqual((len(old), len(new)), (2, 3))
        report = probe.compare(self.root / "old/blockers.jsonl", self.root / "new/blockers.jsonl", self.table)
        self.assertIn("| Blocked legal cards | 2 | 2 |", report)
        self.assertIn("| C20 ", report)
        self.assertIn("- C20 `verb:simultaneous:unlowered` ×1", report)
        self.assertIn("- C25 `operand:token:copy_of` ×1", report)
        self.assertIn("- C33 `grammar:x` ×1", report)
        self.assertNotIn("brand:new", report)

    def test_compare_shows_a_renamed_code_as_unlabelled(self):
        for name, code in (("old", "operand:token:copy_of"), ("new", "brand:new")):
            probe.label(self.write(name, [record("a", [code])]), self.root / name, self.table, None)
        report = probe.compare(self.root / "old/blockers.jsonl", self.root / "new/blockers.jsonl", self.table)
        self.assertIn("| Unlabelled instances | 0 | 1 |", report)
        self.assertIn("| Unlabelled instances added | | 1 |", report)
        self.assertIn("- unlabelled `brand:new` ×1", report)


if __name__ == "__main__":
    unittest.main()
