#!/usr/bin/env python3
"""Shared quiet-by-default output formatting and log capture for repo commands.

Default:
- On success: one short summary line (plus at most 3 capped compiler warnings).
- On failure: first few distinct errors/failures in full, count of the rest,
  and the path of a log file under generated/command-logs/ with everything.
- Full output: set MTG_VERBOSE=1 (or pass --verbose / -v).
- CI (CI=1 / CI=true): prints full failure output so logs are self-contained.
"""
from collections import Counter
from datetime import datetime, timezone
import os
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
LOG_KEEP = 50
MAX_WARNINGS = 3
MAX_ERRORS = 5
MAX_PER_ERROR_SIG = 2
MAX_TEST_FAILURES = 3
MAX_TEST_BODY_LINES = 40
FALLBACK_TAIL_LINES = 30

ANSI_RE = re.compile(r'\x1b\[[0-9;]*[A-Za-z]')
DIAG_HDR_RE = re.compile(r'^(error|warning)(?:\[([^\]]+)\])?: (.+)$')
LOC_RE = re.compile(r'^\s*-->\s+(.+)$')
GUTTER_RE = re.compile(r'^\s*(?:\d*\s*\||=\s+(?:note|help):|-->)')
LIBTEST_RES_RE = re.compile(
    r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;'
)
LIBTEST_FAIL_HDR_RE = re.compile(r'^---- (\S+) (?:stdout|stderr) ----$')
PROGRESS_RE = re.compile(
    r'^\s*(?:Compiling|Checking|Finished|Fresh|Dirty|Updating|Locking|Downloading|Documenting|Blocking)\b'
)
SUMMARY_DIAG_RE = re.compile(
    r'^(?:error: (?:could not compile|aborting due to|test failed, to rerun|build failed|'
    r'process didn\'t exit successfully|command failed)|'
    r'warning: (?:`[^`]+` .* generated \d+ warning|build failed, waiting for other jobs|'
    r'profiles for the non root package|some diagnostics omitted))'
)


def _truthy(value):
    return str(value or '').strip().lower() in ('1', 'true', 'yes', 'on')


def is_verbose(env=None):
    return _truthy((os.environ if env is None else env).get('MTG_VERBOSE'))


def is_ci(env=None):
    return _truthy((os.environ if env is None else env).get('CI'))


def strip_ansi(text):
    return ANSI_RE.sub('', text)


def write_log(name, content, root=ROOT, keep=LOG_KEEP):
    log_dir = Path(root) / 'generated' / 'command-logs'
    log_dir.mkdir(parents=True, exist_ok=True)
    safe = re.sub(r'[^A-Za-z0-9_.-]+', '-', name).strip('-') or 'cmd'
    ts = datetime.now(timezone.utc).strftime('%Y%m%d-%H%M%S')
    path = log_dir / f'{safe}-{ts}-{os.getpid()}.log'
    path.write_text(content, encoding='utf-8', errors='replace')
    try:
        entries = sorted(
            (p for p in log_dir.iterdir() if p.is_file() and p.suffix == '.log'),
            key=lambda p: p.stat().st_mtime,
            reverse=True,
        )
        for stale in entries[keep:]:
            stale.unlink(missing_ok=True)
    except OSError:
        pass
    try:
        return str(path.relative_to(root))
    except ValueError:
        return str(path)


def parse_rustc_blocks(lines):
    """Extract (errors, warnings) diagnostic blocks from rustc/clippy output."""
    errors = []
    warnings = []
    i = 0
    n = len(lines)
    while i < n:
        line = lines[i]
        m = DIAG_HDR_RE.match(line)
        if not m or SUMMARY_DIAG_RE.match(line):
            i += 1
            continue
        kind, code, headline = m.group(1), m.group(2) or '', m.group(3)
        block = [line]
        location = ''
        i += 1
        while i < n:
            cur = lines[i]
            if not cur.strip():
                # Keep an empty line only if the diagnostic continues right after.
                if i + 1 < n and (GUTTER_RE.match(lines[i + 1]) or lines[i + 1].startswith(('note:', 'help:'))):
                    block.append(cur)
                    i += 1
                    continue
                break
            if DIAG_HDR_RE.match(cur) or LIBTEST_RES_RE.match(cur) or LIBTEST_FAIL_HDR_RE.match(cur):
                break
            if PROGRESS_RE.match(cur):
                break
            loc = LOC_RE.match(cur)
            if loc and not location:
                location = loc.group(1).strip()
            block.append(cur)
            i += 1
        entry = {
            'kind': kind,
            'code': code,
            'headline': headline,
            'location': location,
            'text': '\n'.join(block),
            'sig': (kind, code, headline),
        }
        if kind == 'error':
            errors.append(entry)
        else:
            warnings.append(entry)
    return errors, warnings


def parse_libtest(lines):
    """Parse libtest result summaries, failure bodies, and failed test names."""
    passed = failed = ignored = harnesses = 0
    fail_blocks = []
    fail_names = []
    i = 0
    n = len(lines)
    while i < n:
        line = lines[i]
        res = LIBTEST_RES_RE.match(line.strip())
        if res:
            harnesses += 1
            passed += int(res.group(2))
            failed += int(res.group(3))
            ignored += int(res.group(4))
            i += 1
            continue
        fh = LIBTEST_FAIL_HDR_RE.match(line)
        if fh:
            name = fh.group(1)
            body = [line]
            i += 1
            while i < n:
                cur = lines[i]
                if LIBTEST_FAIL_HDR_RE.match(cur) or cur.strip() == 'failures:' or LIBTEST_RES_RE.match(cur.strip()):
                    break
                body.append(cur)
                i += 1
            while body and not body[-1].strip():
                body.pop()
            fail_blocks.append((name, body))
            continue
        if line.strip() == 'failures:':
            i += 1
            while i < n:
                cur = lines[i]
                if not cur.strip():
                    i += 1
                    continue
                if LIBTEST_RES_RE.match(cur.strip()) or LIBTEST_FAIL_HDR_RE.match(cur):
                    break
                if cur.startswith('    ') and not cur.strip().startswith('----'):
                    fail_names.append(cur.strip())
                    i += 1
                else:
                    break
            continue
        i += 1
    return {
        'passed': passed,
        'failed': failed,
        'ignored': ignored,
        'harnesses': harnesses,
        'fail_blocks': fail_blocks,
        'fail_names': fail_names,
    }


def _format_sig(sig):
    kind, code, headline = sig
    tag = f'{kind}[{code}]' if code else kind
    return f'{tag}: {headline}'


def summarize_cargo(subcmd, args, raw_output, rc, elapsed, env=None, root=ROOT, prefix='cargo'):
    """Return quiet formatted text for one Cargo build/check/test/clippy run."""
    clean = strip_ansi(raw_output)
    lines = clean.splitlines()
    errors, warnings = parse_rustc_blocks(lines)
    lt = parse_libtest(lines)
    is_test = lt['harnesses'] > 0 or subcmd in ('test', 't', 'bench')
    tag = f'{prefix} {subcmd}' if prefix else subcmd

    if rc == 0:
        parts = []
        if is_test:
            parts.append(f"{lt['passed']} passed, 0 failed")
            if lt['ignored']:
                parts.append(f"{lt['ignored']} ignored")
            if lt['harnesses'] > 1:
                parts.append(f"{lt['harnesses']} harnesses")
        parts.append(f'{elapsed:.1f}s')
        if warnings:
            parts.append(f'{len(warnings)} warning' + ('s' if len(warnings) != 1 else ''))
        out = [f'{tag}: ok ({", ".join(parts)})']
        if warnings:
            grouped = []
            counts = Counter(w['sig'] for w in warnings)
            seen = set()
            for w in warnings:
                if w['sig'] not in seen:
                    seen.add(w['sig'])
                    grouped.append(w)
            for w in grouped[:MAX_WARNINGS]:
                loc = f" ({w['location']})" if w['location'] else ''
                rep = f" (x{counts[w['sig']]})" if counts[w['sig']] > 1 else ''
                out.append(f"  {_format_sig(w['sig'])}{loc}{rep}")
            shown_total = sum(counts[w['sig']] for w in grouped[:MAX_WARNINGS])
            rem_distinct = len(grouped) - min(len(grouped), MAX_WARNINGS)
            if rem_distinct > 0 or len(warnings) > MAX_WARNINGS:
                log_path = write_log(f'cargo-{subcmd}', raw_output, root=root)
                if rem_distinct > 0:
                    out.append(f'  ... +{len(warnings) - shown_total} more warnings ({rem_distinct} distinct); full log: {log_path}')
                else:
                    out.append(f'  full warnings log: {log_path}')
        return '\n'.join(out) + '\n'

    # Failure path: never hide a failure.
    if is_ci(env):
        body = raw_output.rstrip('\n')
        return (f'{body}\n' if body else '') + f'{tag}: FAILED (exit {rc}, {elapsed:.1f}s)\n'

    log_path = write_log(f'{prefix or "phase"}-{subcmd}', raw_output, root=root)
    out = []

    if errors:
        shown = []
        sig_shown = Counter()
        omitted = []
        for err in errors:
            if len(shown) < MAX_ERRORS and sig_shown[err['sig']] < MAX_PER_ERROR_SIG:
                shown.append(err)
                sig_shown[err['sig']] += 1
            else:
                omitted.append(err)
        for err in shown:
            out.append(err['text'])
        if omitted:
            omitted_counts = Counter(e['sig'] for e in omitted)
            top = ', '.join(f'{cnt}x {_format_sig(sig)}' for sig, cnt in omitted_counts.most_common(3))
            other_cnt = len(omitted) - sum(cnt for _, cnt in omitted_counts.most_common(3))
            if other_cnt > 0:
                top += f', {other_cnt} others'
            out.append(f'... +{len(omitted)} more error' + ('s' if len(omitted) != 1 else '') + f' ({top})')

    if lt['fail_blocks'] or lt['fail_names']:
        shown_names = set()
        for name, body in lt['fail_blocks'][:MAX_TEST_FAILURES]:
            shown_names.add(name)
            if len(body) > MAX_TEST_BODY_LINES:
                out.append('\n'.join(body[:MAX_TEST_BODY_LINES]))
                out.append(f'  ... ({len(body) - MAX_TEST_BODY_LINES} lines truncated; see log)')
            else:
                out.append('\n'.join(body))
        remaining = [n for n, _ in lt['fail_blocks'][MAX_TEST_FAILURES:]]
        for name in lt['fail_names']:
            if name not in shown_names and name not in remaining:
                remaining.append(name)
        if remaining:
            listed = ', '.join(remaining[:15])
            extra = f' (+{len(remaining) - 15} more)' if len(remaining) > 15 else ''
            out.append(f'... +{len(remaining)} more failed test' + ('s' if len(remaining) != 1 else '') + f': {listed}{extra}')

    # Safety net: if structured parsing found nothing (linker, cargo CLI, crash, signal), show tail.
    if not out:
        non_empty = [ln for ln in lines if ln.strip()]
        interesting = [ln for ln in non_empty if not PROGRESS_RE.match(ln)]
        tail = (interesting or non_empty)[-FALLBACK_TAIL_LINES:]
        if tail:
            out.append('\n'.join(tail))

    details = [f'exit {rc}']
    if elapsed > 0:
        details.append(f'{elapsed:.1f}s')
    if is_test and (lt['passed'] or lt['failed']):
        details.append(f"{lt['passed']} passed, {lt['failed']} failed")
    if errors:
        details.append(f'{len(errors)} error' + ('s' if len(errors) != 1 else ''))
    if warnings:
        details.append(f'{len(warnings)} warning' + ('s' if len(warnings) != 1 else ''))
    out.append(f'{tag}: FAILED ({", ".join(details)}) — full log: {log_path}')
    return '\n'.join(out) + '\n'


def format_error_list(tool_name, errors, env=None, root=ROOT, max_shown=MAX_ERRORS):
    """Format a list of check errors: capped locally with a log file, full in CI/verbose."""
    if is_verbose(env) or is_ci(env) or len(errors) <= max_shown:
        return '\n'.join(errors)
    log_path = write_log(tool_name, '\n'.join(errors) + '\n', root=root)
    shown = errors[:max_shown]
    rem = len(errors) - max_shown
    return '\n'.join(shown + [f'... +{rem} more error' + ('s' if rem != 1 else '') + f'; full log: {log_path}'])


if __name__ == '__main__':
    if len(sys.argv) >= 4 and sys.argv[1] == 'summarize-phase':
        label, rc_str = sys.argv[2], sys.argv[3]
        root_dir = Path(sys.argv[4]) if len(sys.argv) >= 5 else ROOT
        raw = sys.stdin.read()
        sys.stdout.write(summarize_cargo(label, [], raw, int(rc_str), 0.0, root=root_dir, prefix='phase'))
        sys.exit(0)
    sys.exit('Usage: quiet_output.py summarize-phase <label> <rc> [root]')
