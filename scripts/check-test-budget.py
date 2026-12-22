#!/usr/bin/env python3
"""Fail when the repo holds more tests, or more engine test lines, than its ceilings.

Test ceiling (Josh, 2026-12-07): counts tracked Rust `#[test]` / `#[tokio::test]`
items, `test(`/`it(` calls in `*.test.*` and `*.spec.*` files, and `def test_` in
Python `test-*.py` files. A table-driven test counts once.

Engine test-line ceiling (Josh, 2026-12-09): lines in engine integration tests
(`crates/*/tests`, except `core/tests/support`), test-gated items and modules and
`tests.rs`/`*_tests.rs` files in engine `src/`, and
`packages/game-engine/tests/fixtures`. Shared helpers (`core/src/testkit*`,
`witness/src`, `core/tests/support`) are not counted.

Neither ceiling is a target: new tests replace old ones, so delete or fold
superseded tests before adding one. Only Josh raises a ceiling.
"""

from collections import defaultdict
from pathlib import PurePosixPath as Path
import re
import subprocess
import sys

MAX_TESTS = 2_000
MAX_ENGINE_TEST_LINES = 65_000

PATTERNS = [
    (re.compile(r"\.rs$"), re.compile(r"^\s*#\[(?:tokio::)?test\b", re.M)),
    (re.compile(r"\.(?:test|spec)\.(?:ts|tsx|mjs|js)$"), re.compile(r"^\s*(?:test|it)(?:\.(?:skip|only|todo))?\(", re.M)),
    (re.compile(r"(?:^|/)test[-_][^/]*\.py$"), re.compile(r"^\s*def test_", re.M)),
]

CRATES = Path("packages/game-engine/crates")
FIXTURES = Path("packages/game-engine/tests/fixtures")
SUPPORT = CRATES / "core/tests/support"
HELPERS = (SUPPORT, CRATES / "core/src/testkit", CRATES / "core/src/testkit.rs", CRATES / "witness/src")
GATE = re.compile(r"^(\s*)#\[cfg\((.*)\)\]")
TEST_NAME = re.compile(r"(?:^|_)tests\.rs$")
MODULE = re.compile(r"^(?:pub(?:\([^)]*\))? )?mod (\w+);")
OVERRIDE = re.compile(r'#\[path\s*=\s*"([^"]+)"\]')


def read(path):
    with open(path, encoding="utf-8", errors="replace") as handle:
        return handle.read()


def lines_of(body):
    return body.removesuffix("\n").split("\n") if body else []


def is_test_cfg(expression):
    return "not(test)" not in expression and re.search(r'\btest\b|feature\s*=\s*"(?:testkit|frozen-witness)"', expression)


def gated_end(lines, start, indentation):
    """End of a test-gated item; rustfmt closes it at the gate's indentation."""
    for line in range(start, len(lines)):
        text = lines[line].strip()
        if text.startswith(("#[", "///", "// ")):
            continue
        if text.endswith((";", "}")):
            return line + 1
        if lines[line].rstrip().endswith("{"):
            for end in range(line + 1, len(lines)):
                if lines[end].startswith(indentation + "}") and not lines[end][len(indentation):].startswith(" }"):
                    return end + 1
    return len(lines)


def inline_lines(sources):
    """Test-gated spans in engine `src/`, following gated `mod x;` into their files."""
    spans = defaultdict(set)
    whole = set()

    def follow(file, name, override=None):
        folder = file.parent if file.stem in {"lib", "main", "mod"} else file.with_suffix("")
        choices = [file.parent / override] if override else [folder / f"{name}.rs", folder / name / "mod.rs"]
        whole.update(choice for choice in choices if choice in sources)

    for file, lines in sources.items():
        # A `tests/` binary can include a test file through `#[path]`, with no gate in `src/`.
        if TEST_NAME.search(file.name) or lines and lines[0].startswith("#![cfg(test)]"):
            whole.add(file)
        for index, line in enumerate(lines):
            gate = GATE.match(line)
            if not gate or not is_test_cfg(gate[2]):
                continue
            end = gated_end(lines, index + 1, gate[1])
            spans[file].update(range(index, end))
            override = None
            for declaration in lines[index + 1 : min(end, index + 6)]:
                if custom := OVERRIDE.search(declaration):
                    override = custom[1]
                if module := MODULE.match(declaration.strip()):
                    follow(file, module[1], override)
                    break
    seen = set()
    while pending := whole - seen:
        for file in pending:
            seen.add(file)
            for line in sources[file]:
                if module := MODULE.match(line.strip()):
                    follow(file, module[1])
    return sum(len(sources[file]) if file in whole else len(spans[file]) for file in sources)


def engine_test_lines(files):
    counted = 0
    sources = {}
    for name in files:
        path = Path(name)
        if path.is_relative_to(FIXTURES):
            lines = lines_of(read(name))
            if path.parent.name == "provenance" and path.suffix == ".json" and len(lines) != 1:
                sys.exit(f"{name}: keep each fixture provenance record on one line")
            counted += len(lines)
        elif path.is_relative_to(CRATES) and len(path.parts) > 5 and not any(path.is_relative_to(h) for h in HELPERS):
            folder = path.parts[4]
            if folder == "tests":
                counted += len(lines_of(read(name)))
            elif folder == "src" and path.suffix == ".rs":
                sources[path] = lines_of(read(name))
    return counted + inline_lines(sources)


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
    engine = engine_test_lines(files)
    print(f"Engine test lines: {engine:,}/{MAX_ENGINE_TEST_LINES:,} (integration tests, test-gated src, fixtures).")
    failed = 0
    if total > MAX_TESTS:
        print("Over the test ceiling: delete tests your change supersedes, or fold cases into an existing table.", file=sys.stderr)
        failed = 1
    if engine > MAX_ENGINE_TEST_LINES:
        print("Over the engine test-line ceiling: fold cases into scenario or table rows, use shared helpers, or delete superseded tests and fixtures.", file=sys.stderr)
        failed = 1
    return failed


if __name__ == "__main__":
    sys.exit(main())
