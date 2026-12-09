#!/usr/bin/env python3
"""Fail when tests are more than a quarter of a change's added code (Josh, 2026-12-09).

Usage: check-test-share.py [BASE]   (default: the merge base with origin/main)

Counts added lines in Rust, TypeScript and Python source between BASE and HEAD.
A line is test code when its file is test code (a `tests/` directory, the
witness crate, `*.test.*`/`*.spec.*`, `test-*.py`) or it sits at or below the
first `#[cfg(test)]` in a Rust file. Generated data (JSON, snapshots) is not
counted. Test lines may be at most 25% of the counted lines, or 30 lines,
whichever is larger, so a small bug fix can still carry its one test.
"""

import re
import subprocess
import sys

SHARE = 0.25
FLOOR = 30
SOURCE = re.compile(r"\.(?:rs|ts|tsx|mts|mjs|js|py)$")
TEST_FILE = re.compile(
    r"(?:^|/)tests?/|packages/game-engine/crates/witness/|\.(?:test|spec)\.[a-z]+$|(?:^|/)test[-_][^/]*\.py$"
)
HUNK = re.compile(r"^@@ -\S+ \+(\d+)(?:,(\d+))? @@")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def first_test_line(path: str) -> float:
    if not path.endswith(".rs"):
        return float("inf")
    try:
        text = git("show", f"HEAD:{path}")
    except subprocess.CalledProcessError:
        return float("inf")
    for number, line in enumerate(text.splitlines(), 1):
        if line.strip().startswith("#[cfg(test)]"):
            return number
    return float("inf")


def main() -> int:
    base = sys.argv[1] if len(sys.argv) > 1 else git("merge-base", "HEAD", "origin/main").strip()
    test = code = 0
    per_file: dict[str, int] = {}
    path = None
    for line in git("diff", "-U0", "--no-renames", base, "HEAD").splitlines():
        if line.startswith("+++ "):
            name = line[4:].removeprefix("b/")
            path = name if name != "/dev/null" and SOURCE.search(name) else None
            whole = bool(path and TEST_FILE.search(path))
            cut = first_test_line(path) if path and not whole else float("inf")
            continue
        match = HUNK.match(line)
        if match and path:
            start, count = int(match.group(1)), int(match.group(2) or 1)
            tests_here = count if whole else max(0, start + count - max(start, int(min(cut, 1e12))))
            test += tests_here
            code += count - tests_here
            if tests_here:
                per_file[path] = per_file.get(path, 0) + tests_here
    total = test + code
    allowed = max(FLOOR, int(SHARE * total))
    print(f"test-share: {test} test lines of {total} added source lines (limit {allowed}: 25% or {FLOOR})")
    if test <= allowed:
        return 0
    for name, lines in sorted(per_file.items(), key=lambda item: -item[1])[:8]:
        print(f"  {lines:5} {name}")
    print("Cut test lines: one witness card per new behaviour, shared helpers, no per-file copies (AGENTS.md -> Few tests).")
    return 1


if __name__ == "__main__":
    sys.exit(main())
