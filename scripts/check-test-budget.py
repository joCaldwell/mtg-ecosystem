#!/usr/bin/env python3
"""Fail when the repo holds more tests than its ceiling.

Test ceiling (Josh, 2026-12-07): counts tracked Rust `#[test]` / `#[tokio::test]`
items, `test(`/`it(` calls in `*.test.*` and `*.spec.*` files, and `def test_` in
Python `test-*.py` files. A table-driven test counts once.

This ceiling is not a target: new tests replace old ones, so delete or fold
superseded tests before adding one. Only Josh raises the ceiling.
"""

import re
import subprocess
import sys

MAX_TESTS = 2_000

PATTERNS = [
    (re.compile(r"\.rs$"), re.compile(r"^\s*#\[(?:tokio::)?test\b", re.M)),
    (re.compile(r"\.(?:test|spec)\.(?:ts|tsx|mjs|js)$"), re.compile(r"^\s*(?:test|it)(?:\.(?:skip|only|todo))?\(", re.M)),
    (re.compile(r"(?:^|/)test[-_][^/]*\.py$"), re.compile(r"^\s*def test_", re.M)),
]


def read(path):
    with open(path, encoding="utf-8", errors="replace") as handle:
        return handle.read()


def main() -> int:
    files = [f for f in subprocess.run(["git", "ls-files", "-z"], check=True, capture_output=True, text=True).stdout.split("\0") if f]
    counts: dict[str, int] = {}
    for path in files:
        for name, body in PATTERNS:
            if name.search(path):
                found = len(body.findall(read(path)))
                if found:
                    area = path.split("/")[1] if path.startswith("packages/") else path.split("/")[0]
                    counts[area] = counts.get(area, 0) + found
                break
    total = sum(counts.values())
    areas = ", ".join(f"{area} {n}" for area, n in sorted(counts.items(), key=lambda item: -item[1]))
    print(f"Tests: {total:,}/{MAX_TESTS:,} ({areas}).")
    if total > MAX_TESTS:
        print("Over the test ceiling: delete tests your change supersedes, or fold cases into an existing table.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
