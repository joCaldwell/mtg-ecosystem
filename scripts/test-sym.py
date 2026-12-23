#!/usr/bin/env python3
"""Smoke test scripts/sym.py on ten real repo symbols (macros, nested impls, same-named fns, TS)."""
import subprocess, time, unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SYM = ROOT / "scripts/sym.py"


class SymTests(unittest.TestCase):
    def test_ten_real_symbols_and_outline(self) -> None:
        cases = [
            (["show", "ordered_handle"], "macro_rules! ordered_handle"),
            (["show", "arr", "packages/game-engine/crates/env/src/ffi.rs"], "macro_rules! arr"),
            (["show", "impl Drop for Restore", "packages/game-engine/crates/compiler/src/references.rs"], "impl Drop for Restore"),
            (["show", "impl serde::de::Visitor", "packages/game-engine/crates/view/src/visible/players.rs"], "serde::de::Visitor"),
            (["show", "cast_route"], "2 matches for 'cast_route'"),
            (["show", "cast_route", "packages/game-engine/crates/core/src/engine/decision_context/wording/offers.rs"], "offers.rs:"),
            (["show", "Change::admitted", "packages/game-engine/crates/contracts/src/kir/lasting.rs", "--arm", "SubtypeFamily::Land", "--no-docs"], "SubtypeFamily::Land"),
            (["show", "Holder::FromEmblem", "packages/game-engine/crates/contracts/src/kir/lasting.rs"], "FromEmblem,"),
            (["show", "packages/game-engine/crates/contracts/src/cast_option.rs", "CastOption", "names"], "struct CastOption"),
            (["show", "packages/game/web/src/presentation/live-play.ts", "LiveTableModel", "liveStackCards"], "export function liveStackCards"),
            (["outline", "packages/game-engine/crates/contracts/src/kir/lasting.rs"], "fn admitted"),
        ]
        for args, expect in cases:
            t0 = time.perf_counter()
            res = subprocess.run(["python3", str(SYM), *args], cwd=ROOT, capture_output=True, text=True)
            dt = time.perf_counter() - t0
            self.assertEqual(res.returncode, 0, f"{args} failed: {res.stderr}")
            self.assertIn(expect, res.stdout, f"{args} missing {expect!r}")
            self.assertLess(dt, 1.0, f"{args} took {dt:.2f}s >= 1.0s")


if __name__ == "__main__":
    unittest.main()
