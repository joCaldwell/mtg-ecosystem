#!/usr/bin/env python3
"""Bound maintained Markdown and check local links without network or generation."""
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]
# Whole-repository ceilings include manuals, skills, examples and fenced code.
# Consolidate within canonical owners before considering a deliberate policy change.
MAX_FILES = 23
MAX_WORDS = 15_000
MAX_FILE_WORDS = 2_000
CACHE_PATH = re.compile(r"(?<![\w./-])(?:\.{1,2}/)*generated/[\w.-]+")


def markdown_source(path):
    # Fenced examples are not actual links/headings. Preserve inline code in
    # headings: GitHub includes its text in the fragment identifier.
    lines = []
    fence = None
    for line in path.read_text().splitlines():
        marker = re.match(r"^\s*(`{3,}|~{3,})", line)
        if marker:
            token = marker[1]
            if fence is None:
                fence = token
            elif token[0] == fence[0] and len(token) >= len(fence):
                fence = None
            lines.append("")
        else:
            lines.append(line if fence is None else "")
    return "\n".join(lines)


def anchors(source):
    result = set(re.findall(r'\b(?:id|name)=[\"\']([^\"\']+)[\"\']', source))
    seen = {}
    for heading in re.findall(r"^#{1,6}\s+(.+?)\s*#*\s*$", source, re.M):
        text = re.sub(r"<[^>]+>", "", heading).lower()
        text = re.sub(r"[^\w\-\s]", "", text).replace(" ", "-")
        duplicate = seen.get(text, 0)
        seen[text] = duplicate + 1
        result.add(f"{text}-{duplicate}" if duplicate else text)
    return result


def list_docs(root):
    files = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=root
    ).decode().split("\0")
    return sorted({p for p in files if p.lower().endswith((".md", ".markdown", ".mdx")) and (root / p).is_file()})


def inspect_docs(root):
    docs = list_docs(root)
    errors = []
    if len(docs) > MAX_FILES:
        errors.append(f"{len(docs)} Markdown files exceed the {MAX_FILES}-file budget; consolidate existing owners")
    words = {p: len((root / p).read_text().split()) for p in docs}
    total_words = sum(words.values())
    if total_words > MAX_WORDS:
        errors.append(f"{total_words:,} Markdown words exceed the {MAX_WORDS:,}-word budget; remove duplication/history")
    for name, count in words.items():
        if count > MAX_FILE_WORDS:
            errors.append(f"{name}: {count:,} words exceed the {MAX_FILE_WORDS:,}-word document budget")
    sources = {root / p: markdown_source(root / p) for p in docs}
    fragments = {p: anchors(s) for p, s in sources.items()}
    checked = 0
    evidence = 0
    for name in docs:
        path = root / name
        for number, line in enumerate(path.read_text().splitlines(), 1):
            if match := CACHE_PATH.search(line):
                errors.append(f"{name}:{number}: cite a reproduction command instead of {match[0]}")
        source = sources[path]
        links = list(re.finditer(r"\]\(<?([^\s)>]+)>?(?:\s+\"[^\"]*\")?\)", source))
        # Reference-style definitions have the same target semantics.
        links += list(re.finditer(r"^\s*\[[^\]]+\]:\s*<?([^\s>]+)>?", source, re.M))
        for link in links:
            target = urlsplit(link[1])
            if target.scheme or target.netloc:
                continue
            destination = Path(os.path.abspath(path.parent / unquote(target.path))) if target.path else path
            checked += 1
            try:
                relative = destination.relative_to(root)
            except ValueError:
                errors.append(f"{name}: link escapes repository: {link[1]}")
                continue
            if relative.parts and relative.parts[0] == "generated":
                if not CACHE_PATH.search(link[1]):
                    errors.append(f"{name}: cite a reproduction command instead of {link[1]}")
                continue
            if relative.parts and relative.parts[0] == ".scryfall-cache":
                evidence += 1
                continue
            if not destination.exists():
                errors.append(f"{name}: missing target {link[1]}")
            elif target.fragment and destination in fragments and unquote(target.fragment) not in fragments[destination]:
                errors.append(f"{name}: missing anchor {link[1]}")
    return errors, len(docs), total_words, checked, evidence


KINDS = ("Goal", "Architecture", "Agent rules", "Runbook", "Contract", "Active plan")


def inspect_kinds(root, docs):
    """Each doc names its kind right after its title (AGENTS.md, Documentation).

    An Active plan names the event that deletes it: plans and specs are deleted
    once used (Josh, 2026-12-06). Skills (YAML front matter) are exempt.
    """
    errors = []
    for name in docs:
        lines = (root / name).read_text().splitlines()
        if lines and lines[0].strip() == "---":
            continue
        body = [line.strip() for line in lines if line.strip()]
        kind = body[1] if len(body) > 1 and body[0].startswith("#") else ""
        match = re.match(r"Kind: (%s)\b" % "|".join(KINDS), kind)
        if not match:
            errors.append(f"{name}: second line must be 'Kind: <{' | '.join(KINDS)}>'")
        elif match[1] == "Active plan" and "delete" not in kind.lower():
            errors.append(f"{name}: an Active plan's kind line must name the event that deletes it")
    return errors


def main():
    errors, count, words, checked, evidence = inspect_docs(ROOT)
    errors += inspect_kinds(ROOT, list_docs(ROOT))
    if errors:
        import quiet_output
        print(quiet_output.format_error_list("check-docs", errors, root=ROOT), file=sys.stderr)
        return 1
    print(f"Markdown: {count}/{MAX_FILES} files, {words:,}/{MAX_WORDS:,} words, "
          f"at most {MAX_FILE_WORDS:,} words/file; {checked} local links checked "
          f"({evidence} ignored evidence locators excluded).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
