#!/usr/bin/env python3
"""Build, refresh (for batch runs on main) and compare parser archive cuts.

  build NAME [--oracle LOCKED --paper-evidence LOCKED]
                          parse the locked Oracle snapshot with this checkout's
                          parser into generated/archive-cuts/oracle-ast-NAME.jsonl
  refresh [--name NAME]   batch-on-main command: build a fresh standalone archive
                          from inputs.lock.json, publish it to the local input
                          store, and update the oracle-ast-*.jsonl lock entry
  report OLD NEW          list the rows whose status, AST or printed evidence
                          changed between two cuts
"""

import argparse
import collections
from datetime import date
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import inputs  # noqa: E402

ROOT = inputs.ROOT
FIXTURES = inputs.FIXTURES
LOCK = ROOT / 'inputs.lock.json'
BUILDS = ROOT / 'generated/archive-cuts'
NAME = re.compile(r'[a-z][a-z0-9]*(?:-[a-z0-9]+)*')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def pretty(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def archive_name(name):
    require(NAME.fullmatch(name), f'invalid cut name {name!r}')
    return f'oracle-ast-{name}.jsonl'


def git(*args):
    return subprocess.run(['git', *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()


def run_writer(output, *, oracle=None, paper_evidence=None):
    require(bool(oracle) == bool(paper_evidence), '--oracle and --paper-evidence go together')
    sources = ['--input', str(inputs.input_path(oracle)),
               '--paper-evidence', str(inputs.input_path(paper_evidence))] if oracle else []
    output.parent.mkdir(parents=True, exist_ok=True)
    done = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', '--max-old-space-size=8192', 'scripts/archive-parser.ts',
         *sources, '--output', str(output)],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(done.returncode == 0, f'archive writer failed: {done.stderr.strip()}')
    return json.loads(done.stdout)


def build(args):
    output = (args.out or BUILDS).resolve() / archive_name(args.name)
    require(not os.path.lexists(output), f'{output} already exists')
    checks = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', '--test', 'packages/oracle-parser/test/printed-capture.test.ts'],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(checks.returncode == 0,
            f'printed producer tests failed:\n{checks.stdout}{checks.stderr}'.rstrip())
    report = run_writer(output, oracle=args.oracle, paper_evidence=args.paper_evidence)
    return {'archive': os.path.relpath(output, ROOT),
            'sha256': report['registryEntry']['file_sha256'],
            'header_sha256': report['registryEntry']['manifest_sha256'],
            'bytes': report['registryEntry']['r6']['file_bytes']}


def replace_lock_entry(lock, old_name, name, entry, captured_date):
    """Replace the predecessor archive lock entry while retaining all other pins."""
    value = {'sha256': entry['file_sha256'], 'bytes': entry['r6']['file_bytes'],
             'origin': f'Frozen parser cut with header SHA-256 {entry["manifest_sha256"]}',
             'captured': captured_date,
             'usedBy': 'Batch archive admission, releases and cut comparisons'}
    require(old_name in lock['inputs'], f'{old_name} is not in inputs.lock.json')
    lock['inputs'] = {(name if key == old_name else key): (value if key == old_name else pin)
                      for key, pin in lock['inputs'].items()}
    return lock


def refresh(args):
    """Build a fresh archive from locked sources, publish to the input store, and update inputs.lock.json."""
    old_name = inputs.current_archive_name()
    pins = inputs.locked_inputs()
    oracle_sha = pins[inputs.locked_by_prefix('oracle-source-', '.json')].sha256
    paper_sha = pins[inputs.locked_by_prefix('paper-printing-evidence-', '.json')].sha256
    rules_sha = pins[inputs.locked_by_prefix('ComprehensiveRules-', '.txt')].sha256
    parser_sha, generator_sha = inputs.parser_identity()
    try:
        locked = inputs.current_archive()
        if inputs.header_matches(locked, parser_sha, generator_sha, oracle_sha, paper_sha, rules_sha):
            return {'status': 'current', 'archive': old_name, 'sha256': pins[old_name].sha256}
    except ValueError:
        pass
    if getattr(args, 'check', False):
        raise SystemExit(1)
    head_short = git('rev-parse', '--short=10', 'HEAD')
    name = archive_name(args.name or f'batch-{head_short}')
    gen_dir = ROOT / 'generated'
    gen_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.refresh-', dir=gen_dir) as scratch:
        output = Path(scratch) / name
        report = run_writer(output)
        entry = report['registryEntry']
        pin = inputs.Pin(entry['file_sha256'], entry['r6']['file_bytes'], None)
        inputs.publish(output, inputs.store() / pin.sha256, pin, copy=True)
    lock = json.loads(LOCK.read_bytes())
    captured = date.today().isoformat()
    pretty(LOCK, replace_lock_entry(lock, old_name, name, entry, captured))
    return {'status': 'refreshed', 'archive': name, 'sha256': entry['file_sha256'],
            'header_sha256': entry['manifest_sha256'], 'bytes': entry['r6']['file_bytes'],
            'replaced': old_name}


def archive_path(value):
    if value in inputs.locked_inputs():
        return inputs.input_path(value)
    path = Path(value)
    require(path.is_file(), f'{value}: not a locked input name or a file')
    return path


def summarize(path):
    """Compare by Oracle identity and printing so exclusions cannot mask an in-scope row."""
    rows = {}
    with path.open('rb') as handle:
        handle.readline()
        for raw in handle:
            row = json.loads(raw)
            lines, kinds = {}, collections.Counter()
            partial = []
            for face in row.get('faces') or []:
                abilities = []
                for line in (face.get('result') or {}).get('lines') or []:
                    lines[line['text']] = lines.get(line['text'], True) and bool(line['ok'])
                    if line['ok']:
                        ability = line['ability']
                        kinds[ability['kind']] += 1
                        abilities.append(ability)
                partial.append(abilities)
            ast = row.get('astSha256')
            if ast is None and row['status'] == 'unsupported':
                ast = sha(json.dumps(partial, sort_keys=True).encode())
            identity = (row['oracleIdentity'], row['source']['id'])
            rows[identity] = (row['source']['name'], row['status'], ast,
                              row.get('printedSha256'), lines, kinds)
    return rows


def report(args):
    old_path, new_path = archive_path(args.old), archive_path(args.new)
    old, new = summarize(old_path), summarize(new_path)
    statuses, kinds, changed_kinds = (collections.Counter() for _ in range(3))
    examples = collections.defaultdict(list)
    changed, parsed, failed = set(), 0, 0
    for key in sorted(old.keys() | new.keys()):
        oid, _ = key
        a, b = old.get(key), new.get(key)
        if a is None or b is None:
            statuses['added' if a is None else 'removed'] += 1
            changed.add(oid)
            if a is None:
                kinds.update(b[5])
                changed_kinds.update(b[5].keys())
            else:
                kinds.subtract(a[5])
                changed_kinds.update(a[5].keys())
            continue
        if a[1:4] == b[1:4]:
            continue
        changed.add(oid)
        transition = f'{a[1]} -> {b[1]}' if a[1] != b[1] else (
            f'{a[1]}, AST changed' if a[2] != b[2] else f'{a[1]}, evidence only')
        statuses[transition] += 1
        if len(examples[transition]) < 5:
            examples[transition].append(b[0])
        for text, ok in b[4].items():
            was = a[4].get(text)
            parsed += ok and was is False
            failed += (not ok) and was is True
        kinds.update(b[5])
        kinds.subtract(a[5])
        changed_kinds.update(a[5].keys() | b[5].keys())
    witnesses = sorted({path.stem for path in (FIXTURES / 'cards').glob('*.json')} & changed)
    args.out.mkdir(parents=True, exist_ok=True)
    changed_ids = args.out / 'changed-ids.txt'
    changed_ids.write_text(''.join(f'{oid}\n' for oid in sorted(changed)), encoding='utf-8')
    changed_rows = statuses.total()
    out = [f'# Archive cut report: {args.old} -> {args.new}', '',
           f'Changed rows: {changed_rows}. Lines (by text) newly parsed: {parsed}; newly failed: {failed}.',
           '', '| Change | Rows | Examples |', '| --- | --- | --- |']
    out += [f'| {t} | {n} | {", ".join(examples[t])} |' for t, n in statuses.most_common()]
    out += ['', '| Ability kind | Changed rows containing kind | Net parsed lines |', '| --- | --- | --- |']
    out += [f'| {kind} | {n} | {kinds[kind]:+d} |' for kind, n in sorted(changed_kinds.items())]
    out += ['', f'Witness fixtures whose rows changed: {len(witnesses)}', *(f'- {oid}' for oid in witnesses),
            '', 'To compare blocker concepts, run each probe from the checkout where its archive is current.',
            '', '```sh']
    probe_dirs = [args.out / 'old-blockers', args.out / 'new-blockers']
    for path, destination in zip((old_path, new_path), probe_dirs, strict=True):
        out.append(shlex.join(['python3', 'scripts/blocker-probe.py', 'run', '--archive', str(path.resolve()),
                               '--only', str(changed_ids.resolve()), '--out', str(destination.resolve())]))
    out += [shlex.join(['python3', 'scripts/blocker-probe.py', 'compare',
                        *(str((path / 'blockers.jsonl').resolve()) for path in probe_dirs)]), '```', '']
    (args.out / 'report.md').write_text('\n'.join(out), encoding='utf-8')
    return {'changed': changed_rows, 'newly_parsed_lines': parsed, 'newly_failed_lines': failed,
            'witness_fixtures_changed': len(witnesses), 'report': str(args.out / 'report.md')}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    built = commands.add_parser('build', help="write a standalone archive cut with this checkout's parser")
    built.add_argument('name')
    built.add_argument('--out', type=Path, help=f'output directory (default {BUILDS.relative_to(ROOT)})')
    built.add_argument('--oracle', help='locked Oracle Cards snapshot name to read instead of the default one')
    built.add_argument('--paper-evidence', help='locked paper-printing evidence name to read with --oracle')
    refreshed = commands.add_parser('refresh', help='batch refresh: build, publish to input store, update inputs.lock.json')
    refreshed.add_argument('--name', help='cut name (defaults to batch-<short-sha>)')
    refreshed.add_argument('--check', action='store_true', help='exit 0 if locked archive matches HEAD, 1 if stale')
    reported = commands.add_parser('report', help='rows that changed between two cuts')
    reported.add_argument('old', help='locked input name or archive path')
    reported.add_argument('new', help='locked input name or archive path')
    reported.add_argument('--out', type=Path, default=ROOT / 'generated/archive-cut-report')
    args = parser.parse_args()
    try:
        result = {'build': build, 'refresh': refresh, 'report': report}[args.command](args)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as error:
        raise SystemExit(f'archive-cut {args.command}: {error}') from None
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
