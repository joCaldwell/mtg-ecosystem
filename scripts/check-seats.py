#!/usr/bin/env python3
"""Rust that takes a seat for one of a fixed number: ask `Seating` instead.

A reminder, not a proof: `* 4`, `[T; 4]` and `cursor < 4` pass."""
import re
import subprocess
import sys

FIXED = re.compile(
    r"PlayerId\([^)]*%"
    r"|\d\s*\.\.=?\s*\d+\)?\s*\.map\(PlayerId"
    r"|\b(?:player|seat|viewer|owner|controller|active|chooser)(?:\.0|_id\.0)\s*(?:<|>=)\s*\d"
)
TESTS = re.compile(r"/(tests?|testkit)/|tests?\.rs$|_witness\.rs$|/seating\.rs$")

listed = subprocess.run(
    ["git", "ls-files", "-z", "packages/game-engine/crates/*.rs", "packages/game-server/src/*.rs"],
    capture_output=True, text=True, check=True).stdout
hits = []
for path in filter(None, listed.split("\0")):
    if TESTS.search(path):
        continue
    with open(path, encoding="utf-8") as file:
        source = file.read().split("\n#[cfg(test)]\nmod ")[0]
    hits += [f"{path}:{n}: {line.strip()}" for n, line in enumerate(source.split("\n"), 1) if FIXED.search(line)]
if hits:
    print("A game has two to six players; ask `Seating` who is a seat:", *hits, sep="\n  ")
sys.exit(bool(hits))
