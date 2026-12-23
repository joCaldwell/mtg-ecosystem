#!/usr/bin/env python3
"""Enforce size budgets, doc comments, and reuse across shared engine test helpers.

Prevents the shared test-helper layer from growing into a drawer of one-off
functions or near-twin modules:
  1. Only declared helper files may exist in each helper directory.
  2. Each helper module stays within its hard line ceiling.
  3. Every public helper item carries a `///` doc comment.
  4. Every public helper function, method, or macro has at least 2 distinct calling files.
"""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
CRATES = ROOT / "packages/game-engine/crates"

HELPER_DIRS: dict[Path, set[str]] = {
    CRATES / "core/src/testkit": {"board.rs", "driver.rs", "play.rs"},
    CRATES / "core/tests/support": {"mod.rs"},
    CRATES / "witness/src": {"lib.rs", "scenario.rs"},
}

LINE_BUDGETS: dict[Path, int] = {
    CRATES / "core/src/testkit/board.rs": 270,
    CRATES / "core/src/testkit/driver.rs": 460,
    CRATES / "core/src/testkit/play.rs": 420,
    CRATES / "core/tests/support/mod.rs": 260,
    CRATES / "witness/src/lib.rs": 180,
    CRATES / "witness/src/scenario.rs": 1600,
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
    CRATES / "witness/src/scenario.rs": [CRATES / "witness/tests"],
}

FREE_FN_QUALIFIERS: dict[Path, tuple[str, ...]] = {
    CRATES / "core/src/testkit/board.rs": ("testkit", "mtg_core"),
    CRATES / "core/src/testkit/driver.rs": ("testkit", "mtg_core"),
    CRATES / "core/src/testkit/play.rs": ("testkit", "mtg_core"),
    CRATES / "core/tests/support/mod.rs": ("support",),
    CRATES / "witness/src/lib.rs": ("mtg_witness",),
    CRATES / "witness/src/scenario.rs": ("mtg_witness", "scenario"),
}

MIN_CALLER_FILES = 2

RUST_NOISE = re.compile(
    r"(//[^\n]*|/\*.*?\*/)|(?:r(#+)\".*?\"\2|\"(?:\\.|[^\"\\])*\"|'(?:\\u\{[0-9a-fA-F]+\}|\\.|[^'\\\n])')",
    re.S,
)
PUB_ITEM = re.compile(
    r"^\s*pub\s+(?:(?:const|async|unsafe)\s+)*(?:fn|struct|enum|trait|type|const|static)\s+(\w+)\b"
)
PUB_FN = re.compile(r"^\s*pub\s+(?:(?:const|async|unsafe)\s+)*fn\s+(\w+)\b")
IMPL_HEADER = re.compile(r"^\s*impl(?:<[^>]*>)?\s+(?:[\w:]+<[^>]*>\s+for\s+|[\w:]+\s+for\s+)?(\w+)\b")
MACRO_DEF = re.compile(r"^\s*macro_rules!\s+(\w+)\b")
SELF_PARAM = re.compile(r"^\s*(?:&(?:'\w+\s+)?(?:mut\s+)?|mut\s+)?self\b")


def strip_noise(text: str) -> str:
    return RUST_NOISE.sub(lambda m: " " if m.group(1) else " _ ", text)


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


def extract_params(lines: list[str], start_idx: int) -> str:
    buf = ""
    started = False
    depth = 0
    for idx in range(start_idx, min(len(lines), start_idx + 25)):
        for ch in lines[idx]:
            if ch == "(":
                if started:
                    buf += ch
                started = True
                depth += 1
            elif ch == ")" and started:
                depth -= 1
                if depth == 0:
                    return buf
                buf += ch
            elif started:
                buf += ch
    return buf


def count_top_level_items(s: str, *, is_def: bool) -> int:
    s = s.strip()
    if not s:
        return 0
    if is_def:
        s = s.replace("->", "  ")
    count = 1
    depth = 0
    in_closure_params = False
    i = 0
    while i < len(s):
        ch = s[i]
        if ch in "([{" or (is_def and ch == "<"):
            depth += 1
        elif ch in ")]}" or (is_def and ch == ">"):
            depth = max(0, depth - 1)
        elif not is_def and depth == 0 and ch == "|":
            if i + 1 < len(s) and s[i + 1] == "|":
                i += 2
                continue
            in_closure_params = not in_closure_params
        elif ch == "," and depth == 0 and not in_closure_params:
            count += 1
        i += 1
    if s.endswith(","):
        count -= 1
    return count


def call_arg_count(code: str, open_paren: int) -> int | None:
    depth = 0
    buf: list[str] = []
    for ch in code[open_paren:]:
        if ch == "(":
            if depth > 0:
                buf.append(ch)
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return count_top_level_items("".join(buf), is_def=False)
            buf.append(ch)
        else:
            if depth > 0:
                buf.append(ch)
    return None


def collect_callables(lines: list[str]) -> list[tuple[int, str, str, str | None, int | None]]:
    """Return (line_no, name, kind, owner_type, arity) for each public callable in `lines`.

    kind is one of: 'method', 'assoc', 'free', 'macro'.
    """
    callables: list[tuple[int, str, str, str | None, int | None]] = []
    brace_depth = 0
    impl_stack: list[tuple[int, str]] = []  # (brace_depth_inside_impl, TypeName)
    pending_impl: str | None = None

    for idx, line in enumerate(lines):
        code = strip_noise(line)
        if brace_depth == 0:
            if m := IMPL_HEADER.match(code):
                pending_impl = m.group(1)

        current_impl = impl_stack[-1][1] if impl_stack else None

        if m := PUB_FN.match(code):
            name = m.group(1)
            params = extract_params(lines, idx)
            n_params = count_top_level_items(params, is_def=True)
            if current_impl is not None:
                is_method = bool(SELF_PARAM.match(params))
                kind = "method" if is_method else "assoc"
                arity = max(0, n_params - 1) if is_method else n_params
                callables.append((idx + 1, name, kind, current_impl, arity))
            else:
                callables.append((idx + 1, name, "free", None, n_params))
        elif (m := MACRO_DEF.match(code)) and is_macro_exported(lines, idx):
            callables.append((idx + 1, m.group(1), "macro", None, None))

        for ch in code:
            if ch == "{":
                brace_depth += 1
                if pending_impl is not None and brace_depth == 1:
                    impl_stack.append((brace_depth, pending_impl))
                    pending_impl = None
            elif ch == "}":
                if impl_stack and impl_stack[-1][0] == brace_depth:
                    impl_stack.pop()
                brace_depth = max(0, brace_depth - 1)
        if pending_impl is not None and ";" in code:
            pending_impl = None

    return callables


def file_calls(
    path: Path,
    code: str,
    name: str,
    kind: str,
    owner: str | None,
    arity: int | None,
    qualifiers: tuple[str, ...],
    get_stripped,
) -> bool:
    esc = re.escape(name)
    qual_pat = "|".join(re.escape(q) for q in qualifiers)
    if kind == "macro":
        if re.search(rf"\b(?:{qual_pat})::\s*{esc}\s*!", code):
            return True
        if re.search(rf"\bmacro_rules!\s+{esc}\b", code):
            return False
        if m := re.search(rf"\buse\s+[^{{;]*\b(?:{qual_pat})::\s*{esc}\s+as\s+(\w+)\s*;", code):
            if re.search(rf"\b{re.escape(m.group(1))}\s*!", code):
                return True
        imports_macro = bool(
            re.search(
                rf"\buse\s+[^{{;]*\b(?:{qual_pat})::(?:\*\s*;|{esc}\b|\{{[^}}]*\b{esc}\b[^}}]*\}})",
                code,
            )
            or re.search(r"\buse\s+super::\*", code)
        )
        return imports_macro and bool(re.search(rf"\b{esc}\s*!", code))

    if kind == "method":
        owner_esc = re.escape(owner or "")
        for m in re.finditer(rf"\.\s*{esc}\s*(?:::<[^>]*>)?\s*\(", code):
            if arity is None or call_arg_count(code, m.end() - 1) == arity:
                return True
        for m in re.finditer(rf"\b{owner_esc}(?:::<[^>]*>)?::{esc}\s*(?:::<[^>]*>)?\s*\(", code):
            if arity is None or call_arg_count(code, m.end() - 1) == arity + 1:
                return True
        return False

    if kind == "assoc":
        owner_esc = re.escape(owner or "")
        for m in re.finditer(rf"\b{owner_esc}(?:::<[^>]*>)?::{esc}\s*(?:::<[^>]*>)?\s*\(", code):
            if arity is None or call_arg_count(code, m.end() - 1) == arity:
                return True
        return False

    # Free function: match calls qualified by the helper's module/crate, aliased
    # imports (`use ...::<qual>::{..., name as alias}`), or unqualified calls when
    # the file imports `name` (or `*`) from that helper without shadowing it.
    if re.search(rf"\b(?:{qual_pat})::\s*{esc}\s*(?:::<[^>]*>)?\s*\(", code):
        return True
    for m in re.finditer(
        rf"\buse\s+[^{{;]*\b(?:{qual_pat})::(?:{esc}\s+as\s+(\w+)\s*;|\{{[^}}]*\b{esc}\s+as\s+(\w+)\b[^}}]*\}})",
        code,
    ):
        alias = m.group(1) or m.group(2)
        if alias and re.search(rf"(?<![.\w:])\b{re.escape(alias)}\s*(?:::<[^>]*>)?\s*\(", code):
            return True
    if re.search(rf"\bfn\s+{esc}\b", code):
        return False
    imports_item = bool(
        re.search(
            rf"\buse\s+[^{{;]*\b(?:{qual_pat})::(?:\*\s*;|{esc}\s*;|\{{[^}}]*\b{esc}\b(?!\s+as\b)[^}}]*\}})",
            code,
        )
    )
    if not imports_item and "testkit" in qualifiers and re.search(r"\buse\s+super::\*", code):
        parent_candidates = [path.parent.with_suffix(".rs"), path.parent / "mod.rs"]
        parent_shadows = any(
            p.is_file() and re.search(rf"\bfn\s+{esc}\b", get_stripped(p))
            for p in parent_candidates
        )
        imports_item = not parent_shadows
    if not imports_item:
        return False
    return bool(re.search(rf"(?<![.\w:])\b{esc}\s*(?:::<[^>]*>)?\s*\(", code))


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

        for idx, line in enumerate(lines):
            if m := PUB_ITEM.match(line):
                if not has_doc_comment(lines, idx):
                    errors.append(
                        f"{rel}:{idx + 1}: public helper `{m.group(1)}` needs a one-line `///` doc comment"
                    )
            elif (m := MACRO_DEF.match(line)) and is_macro_exported(lines, idx):
                if not has_doc_comment(lines, idx):
                    errors.append(
                        f"{rel}:{idx + 1}: exported macro `{m.group(1)}!` needs a one-line `///` doc comment"
                    )

        callables = collect_callables(lines)

        candidate_files: list[Path] = []
        for scope in CALLER_SCOPES[helper]:
            if scope.is_dir():
                for path in sorted(scope.rglob("*.rs")):
                    if path != helper:
                        candidate_files.append(path)

        qualifiers = FREE_FN_QUALIFIERS[helper]
        for line_no, name, kind, owner, arity in callables:
            callers = sum(
                1
                for path in candidate_files
                if file_calls(
                    path, get_stripped(path), name, kind, owner, arity, qualifiers, get_stripped
                )
            )
            if callers < MIN_CALLER_FILES:
                label = (
                    f"{name}!"
                    if kind == "macro"
                    else f"{owner}::{name}()"
                    if owner
                    else f"{name}()"
                )
                errors.append(
                    f"{rel}:{line_no}: helper `{label}` has only {callers} calling file(s) "
                    f"(minimum {MIN_CALLER_FILES}); keep single-use helpers local to the test file"
                )

    if errors:
        import quiet_output
        print(quiet_output.format_error_list("check-test-helpers", errors, root=ROOT), file=sys.stderr)
        return 1

    totals = ", ".join(
        f"{p.relative_to(CRATES)} {len(p.read_text().splitlines())}/{b}"
        for p, b in LINE_BUDGETS.items()
    )
    print(f"Test helpers OK ({totals}).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
