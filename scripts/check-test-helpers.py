#!/usr/bin/env python3
"""Enforce size budgets, doc comments, and reuse across shared engine test helpers.

Prevents the shared test-helper layer from growing into a drawer of one-off
functions or near-twin modules:
  1. Only declared helper files may exist in each helper directory.
  2. Each helper module stays within its hard line ceiling.
  3. Every public helper item carries a `///` doc comment.
  4. Every public helper function or macro has at least 2 distinct calling files.
"""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
CRATES = ROOT / "packages/game-engine/crates"

HELPER_DIRS: dict[Path, set[str]] = {
    CRATES / "core/src/testkit": {"board.rs", "driver.rs", "play.rs"},
    CRATES / "core/tests/support": {"mod.rs"},
    CRATES / "witness/src": {"lib.rs"},
}

LINE_BUDGETS: dict[Path, int] = {
    CRATES / "core/src/testkit/board.rs": 270,
    CRATES / "core/src/testkit/driver.rs": 460,
    CRATES / "core/src/testkit/play.rs": 420,
    CRATES / "core/tests/support/mod.rs": 260,
    CRATES / "witness/src/lib.rs": 180,
}

CALLER_SCOPES: dict[Path, list[Path]] = {
    CRATES / "core/src/testkit/board.rs": [
        CRATES / "core/tests",
        CRATES / "witness",
        CRATES / "sim/src",
    ],
    CRATES / "core/src/testkit/driver.rs": [
        CRATES / "core/tests",
        CRATES / "witness",
        CRATES / "sim/src",
    ],
    CRATES / "core/src/testkit/play.rs": [
        CRATES / "core/tests",
        CRATES / "witness",
        CRATES / "sim/src",
    ],
    CRATES / "core/tests/support/mod.rs": [CRATES / "core/tests"],
    CRATES / "witness/src/lib.rs": [CRATES / "witness/tests"],
}

MIN_CALLER_FILES = 2

RUST_NOISE = re.compile(
    r"//[^\n]*|/\*.*?\*/|r(#+)\".*?\"\1|\"(?:\\.|[^\"\\])*\"|'(?:\\u\{[0-9a-fA-F]+\}|\\.|[^'\\\n])'",
    re.S,
)
PUB_ITEM = re.compile(r"^\s*pub\s+(?:async\s+)?(?:fn|struct|enum|trait)\s+(\w+)\b")
PUB_FN = re.compile(r"^\s*pub\s+(?:async\s+)?fn\s+(\w+)\b")
MACRO_DEF = re.compile(r"^\s*macro_rules!\s+(\w+)\b")


def strip_noise(text: str) -> str:
    return RUST_NOISE.sub(" ", text)


def has_doc_comment(lines: list[str], index: int) -> bool:
    j = index - 1
    while j >= 0:
        s = lines[j].strip()
        if s.startswith("///"):
            return True
        if s.startswith("#["):
            j -= 1
            continue
        break
    return False


def is_macro_exported(lines: list[str], index: int) -> bool:
    j = index - 1
    while j >= 0 and lines[j].strip().startswith(("#[", "///")):
        if "#[macro_export]" in lines[j]:
            return True
        j -= 1
    return False


def main() -> int:
    errors: list[str] = []

    # 1. File caps per helper directory
    for directory, allowed in HELPER_DIRS.items():
        actual = {p.relative_to(directory).as_posix() for p in directory.rglob("*.rs")}
        extra = sorted(actual - allowed)
        missing = sorted(allowed - actual)
        rel = directory.relative_to(ROOT)
        if extra:
            errors.append(
                f"{rel}: unexpected helper file(s) {extra}; extend an existing helper module instead of adding near-twins"
            )
        if missing:
            errors.append(f"{rel}: missing declared helper file(s) {missing}")

    # Cache stripped code of candidate caller files
    stripped_cache: dict[Path, str] = {}

    def get_stripped(path: Path) -> str:
        if path not in stripped_cache:
            stripped_cache[path] = strip_noise(path.read_text(encoding="utf-8", errors="replace"))
        return stripped_cache[path]

    # 2, 3, 4. Line budgets, doc comments, and >=2 callers
    for helper, budget in LINE_BUDGETS.items():
        if not helper.is_file():
            continue
        rel = helper.relative_to(ROOT)
        text = helper.read_text(encoding="utf-8")
        lines = text.splitlines()
        if len(lines) > budget:
            errors.append(f"{rel}: {len(lines)} lines exceeds helper budget of {budget}")

        callables: list[tuple[int, str, bool]] = []  # (line_no, name, is_macro)
        for idx, line in enumerate(lines):
            if m := PUB_ITEM.match(line):
                if not has_doc_comment(lines, idx):
                    errors.append(f"{rel}:{idx + 1}: public helper `{m.group(1)}` needs a one-line `///` doc comment")
            if m := PUB_FN.match(line):
                callables.append((idx + 1, m.group(1), False))
            elif (m := MACRO_DEF.match(line)) and is_macro_exported(lines, idx):
                if not has_doc_comment(lines, idx):
                    errors.append(f"{rel}:{idx + 1}: exported macro `{m.group(1)}!` needs a one-line `///` doc comment")
                callables.append((idx + 1, m.group(1), True))

        candidate_files: list[Path] = []
        for scope in CALLER_SCOPES[helper]:
            if scope.is_dir():
                for path in sorted(scope.rglob("*.rs")):
                    if path != helper:
                        candidate_files.append(path)

        for line_no, name, is_macro in callables:
            pattern = (
                re.compile(rf"\b{re.escape(name)}\s*!")
                if is_macro
                else re.compile(rf"(?<!fn )\b{re.escape(name)}\s*(?:::<[^>]*>)?\s*\(")
            )
            callers = sum(1 for path in candidate_files if pattern.search(get_stripped(path)))
            if callers < MIN_CALLER_FILES:
                kind = f"{name}!" if is_macro else f"{name}()"
                errors.append(
                    f"{rel}:{line_no}: helper `{kind}` has only {callers} calling file(s) "
                    f"(minimum {MIN_CALLER_FILES}); keep single-use helpers local to the test file"
                )

    if errors:
        for err in errors:
            print(err, file=sys.stderr)
        return 1

    totals = ", ".join(
        f"{p.relative_to(CRATES)} {len(p.read_text().splitlines())}/{b}"
        for p, b in LINE_BUDGETS.items()
    )
    print(f"Test helpers OK ({totals}).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
