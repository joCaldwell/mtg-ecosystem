#!/usr/bin/env python3
"""Rules of one format written into code: ask the format's row in formats.json.

A reminder, not a proof: `cards.length === 60` passes."""
import json
import re
import subprocess
import sys

DATA = "packages/game-engine/crates/contracts/formats.json"
with open(DATA, encoding="utf-8") as file:
    # "commander" is also a role, and "standard" an ordinary word.
    IDS = "|".join(row["id"] for row in json.load(file) if row["id"] not in ("commander", "standard"))
FIXED = re.compile(
    rf"""["'](?:{IDS})["']"""
    r"""|\bformat(?:\.id|\.as_str\(\))?\s*(?:===?|!==?)\s*["']"""
    r"|commander_legality|delta_to_100|\bDECK_SIZE\b|\blife: 40\b|/ ?100 cards"
)
# db.ts moves the old column in a database step.
TESTS = re.compile(r"/deck-builder/src/db\.ts$|/(tests?|testkit|browser-checks|benches|examples)/|tests?\.rs$|_witness\.rs$|\.test\.tsx?$")

listed = subprocess.run(
    ["git", "ls-files", "-z", "packages/*.rs", "packages/*.ts", "packages/*.tsx",
     ":!packages/game-engine/rl/data", ":!packages/game-server/sdk/generated"],
    capture_output=True, text=True, check=True).stdout
hits = []
for path in filter(None, listed.split("\0")):
    if TESTS.search(path):
        continue
    with open(path, encoding="utf-8") as file:
        source = file.read().split("\n#[cfg(test)]\nmod ")[0]
    hits += [f"{path}:{n}: {line.strip()[:160]}" for n, line in enumerate(source.split("\n"), 1) if FIXED.search(line)]
if hits:
    print(f"A format's rules live in {DATA}; ask its row:", *hits, sep="\n  ")
sys.exit(bool(hits))
