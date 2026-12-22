#!/usr/bin/env python3
"""Fail when net new tests are more than a quarter of a change's code (Josh, 2026-12-09).

Usage: check-test-share.py [BASE]   (default: the merge base with origin/main)

Counts added lines in Rust, TypeScript and Python source between BASE and HEAD.
A line is test code when its file is test code (a `tests/` directory, the
witness crate, `*.test.*`/`*.spec.*`, `test-*.py`, `tests.rs`/`*_tests.rs`, or
a Rust module declared `#[cfg(test)] mod name;`, with its submodules) or it sits
at or below the first inline `#[cfg(test)] mod name {` in a Rust file. Generated data (JSON,
snapshots) is not counted. Test lines are net (added minus deleted, at least 0), so folding
duplicated test helpers never fails. Net test lines may be at most 25% of the
added code plus net test lines, or 30 lines, whichever is larger, so a small
bug fix can still carry its one test.
"""

import re
import subprocess
import sys

SHARE = 0.25
FLOOR = 30
SOURCE = ("*.rs", "*.ts", "*.tsx", "*.mts", "*.mjs", "*.js", "*.py")
TEST_FILE = re.compile(
    r"(?:^|/)tests?/|packages/game-engine/crates/witness/|\.(?:test|spec)\.[a-z]+$|(?:^|/)test[-_][^/]*\.py$|(?:^|[/_])tests\.rs$"
)
GATED_MOD = re.compile(r"^#\[cfg\(test\)\]\n(?:#\[.*\]\n)*(?:pub(?:\([^)]*\))? )?mod (\w+);", re.M)
HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def gated_modules(rev: str) -> tuple[str, ...]:
    """Paths (`x.rs` and `x/`) of the modules `rev` declares `#[cfg(test)] mod x;`."""
    found: list[str] = []
    for path in git("ls-tree", "-r", "--name-only", rev, "--", "packages/game-engine/crates").splitlines():
        if not path.endswith(".rs") or TEST_FILE.search(path):
            continue
        stem = path.removesuffix(".rs")
        folder = stem.rsplit("/", 1)[0] if stem.endswith(("/lib", "/main", "/mod")) else stem
        for name in GATED_MOD.findall(git("show", f"{rev}:{path}")):
            found += [f"{folder}/{name}.rs", f"{folder}/{name}/"]
    return tuple(found)


def is_gated(path: str, gated: tuple[str, ...]) -> bool:
    return any(path == entry or (entry.endswith("/") and path.startswith(entry)) for entry in gated)


def first_test_line(rev: str, path: str) -> float:
    if not path.endswith(".rs"):
        return float("inf")
    try:
        text = git("show", f"{rev}:{path}")
    except subprocess.CalledProcessError:
        return float("inf")
    lines = text.splitlines()
    for number, line in enumerate(lines, 1):
        # Only an inline `#[cfg(test)] mod name {` opens the test tail; a gated
        # fn, statement or `mod name;` declaration is not test code below it.
        if line.startswith("#[cfg(test)]"):
            following = next((rest for rest in lines[number:] if rest.strip()), "")
            if re.match(r"(?:pub(?:\([^)]*\))? )?mod \w+ \{", following):
                return number
    return float("inf")


def main() -> int:
    base = sys.argv[1] if len(sys.argv) > 1 else git("merge-base", "HEAD", "origin/main").strip()
    added_test = deleted_test = code = 0
    per_file: dict[str, int] = {}
    old = new = None
    old_gated, new_gated = gated_modules(base), gated_modules("HEAD")
    # Keep fixture cards and per-card provenance out of the source diff.
    for line in git("diff", "-U0", "--no-renames", base, "HEAD", "--", *SOURCE).splitlines():
        if line.startswith("--- "):
            name = line[4:].removeprefix("a/")
            old = name if name != "/dev/null" else None
            continue
        if line.startswith("+++ "):
            name = line[4:].removeprefix("b/")
            new = name if name != "/dev/null" else None
            old_whole = bool(old and (TEST_FILE.search(old) or is_gated(old, old_gated)))
            new_whole = bool(new and (TEST_FILE.search(new) or is_gated(new, new_gated)))
            old_cut = first_test_line(base, old) if old and not old_whole else float("inf")
            new_cut = first_test_line("HEAD", new) if new and not new_whole else float("inf")
            continue
        match = HUNK.match(line)
        if not match:
            continue
        o_start, o_count = int(match.group(1)), int(match.group(2) or 1)
        n_start, n_count = int(match.group(3)), int(match.group(4) or 1)
        if old:
            deleted_test += o_count if old_whole else max(0, o_start + o_count - max(o_start, int(min(old_cut, 1e12))))
        if new:
            tests_here = n_count if new_whole else max(0, n_start + n_count - max(n_start, int(min(new_cut, 1e12))))
            added_test += tests_here
            code += n_count - tests_here
            if tests_here:
                per_file[new] = per_file.get(new, 0) + tests_here
    test = max(0, added_test - deleted_test)
    total = test + code
    allowed = max(FLOOR, int(SHARE * total))
    print(f"test-share: {test} net test lines (+{added_test} -{deleted_test}) of {total} (limit {allowed}: 25% or {FLOOR})")
    if test <= allowed:
        return 0
    for name, lines in sorted(per_file.items(), key=lambda item: -item[1])[:8]:
        print(f"  {lines:5} {name}")
    print("Cut test lines: one witness card per new behaviour, shared helpers, no per-file copies (AGENTS.md -> Few tests).")
    return 1


if __name__ == "__main__":
    sys.exit(main())
