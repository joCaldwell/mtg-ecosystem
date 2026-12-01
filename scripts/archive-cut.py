#!/usr/bin/env python3
"""Build, register and compare parser archive cuts.

  build NAME              parse the locked Oracle snapshot with this checkout's
                          parser into a new generated/archive-cuts/ file
  register NAME --fixture ID... --sim SIM
                          verify a built cut on every row, lock it as a new
                          input and pin its witness fixtures; it becomes the
                          newest (current) cut
  report OLD NEW          list the rows whose status, AST or printed evidence
                          changed between two cuts

A registered archive is immutable: register refuses a name, archive or header
that is already locked or registered, and never rewrites a pinned cut. The
writer is scripts/archive-parser.ts. D0 checks the new cut against the locked
R6 baseline with changed rows listed, and `sim catalog verify --promotion`
runs the full printed-evidence verifier (P1-P10), the population digests and
the name catalog over every row before anything is installed.
"""

import argparse
import collections
import datetime
import hashlib
import json
import os
import re
import shutil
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
ORACLE_ID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}')
# The writer's own sources; a build must come from a committed parser.
PARSER_SOURCES = ['packages/oracle-parser', 'scripts/archive-parser.ts', 'scripts/archive-r7.ts', 'scripts/lib']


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


def current_inputs():
    return json.loads(inputs.current_compile_inputs().read_bytes())


def r6_baseline():
    """The locked R6 archive every R7 cut is checked against (D0)."""
    return inputs.input_path(Path(current_inputs()['r6']['legacyArchive']).name)


def git(*args):
    return subprocess.run(['git', *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()


def build(args):
    output = (args.out or BUILDS) / archive_name(args.name)
    receipt = output.with_suffix('.receipt.json')
    require(archive_name(args.name) not in inputs.locked_inputs(), f'{output.name} is already a locked input')
    require(not os.path.lexists(output) and not os.path.lexists(receipt), f'{output} already exists')
    require(not git('status', '--porcelain', '--', *PARSER_SOURCES),
            'commit the parser first: the registered producer revision must reproduce this cut')
    revision = git('rev-parse', 'HEAD')
    output.parent.mkdir(parents=True, exist_ok=True)
    done = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', 'scripts/archive-parser.ts', '--legacy-baseline', str(r6_baseline()),
         '--legacy-rows', 'changed', '--output', str(output)],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(done.returncode == 0, f'archive writer failed: {done.stderr.strip()}')
    report = {**json.loads(done.stdout), 'producerRevision': revision}
    pretty(receipt, report)
    return {'archive': str(output), 'receipt': str(receipt), 'sha256': report['registryEntry']['file_sha256'],
            'd0': report['d0']['status'], 'producer_revision': revision}


def verify_d0(archive, receipt):
    """Re-run D0 on the built file and require it to match the build receipt."""
    done = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', 'scripts/archive-parser.ts', '--legacy-baseline', str(r6_baseline()),
         '--verify-candidate', str(archive.resolve()), '--legacy-rows', 'changed'],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(done.returncode == 0, f'D0 verification failed: {done.stderr.strip()}')
    verified = json.loads(done.stdout)
    require(verified['status'] == 'candidate' and verified['d0']['status'] == 'passed-with-listed-legacy-changes',
            'D0 did not pass with listed changes')
    entry = {**verified['registryEntry'], 'parser_revision': receipt['producerRevision']}
    require({**receipt['registryEntry'], 'parser_revision': receipt['producerRevision']} == entry,
            'the archive differs from its build receipt')
    require(re.fullmatch(r'[0-9a-f]{40}', entry['parser_revision']), 'build receipt has no producer revision')
    with archive.open('rb') as handle:
        raw = handle.readline(1024 * 1024 + 1)
    require(raw.endswith(b'\n') and sha(raw[:-1]) == entry['manifest_sha256'], 'archive header changed after D0')
    header = json.loads(raw)
    require(header['cut'] == 'r7', 'only R7 cuts can be registered')
    return entry, raw, header


def compile_inputs(entry, header, archive_file):
    """The new cut's compile manifest: the current one with this cut's pins."""
    manifest = current_inputs()
    baseline = inputs.locked_inputs()[Path(manifest['r6']['legacyArchive']).name]
    require(header['baseline']['fileSha256'] == baseline.sha256, 'archive baseline is not the locked R6 archive')
    for role, field in [('oracle', 'corpus'), ('paperEvidence', 'paperEvidence')]:
        source = header[field]
        require(Path(source['snapshotFile']).name == source['snapshotFile'], f'invalid {role} snapshot name')
        manifest[role].update(path=(Path(manifest[role]['path']).parent / source['snapshotFile']).as_posix(),
                              bytes=source['bytes'], sha256=source['sha256'])
    pins = entry['r6']
    manifest['oracle']['canonicalRecordsSha256'] = pins['canonical_records_sha256']
    manifest['scope'] = header['scope']
    manifest['rules'] = {field: header['rules'][field] for field in ('edition', 'sha256')}
    manifest['reader'] = {'revision': entry['parser_revision'], 'sourceSha256': entry['parser_source_sha256']}
    manifest['archive'] = {'file': archive_file, 'schemaVersion': header['schemaVersion'], 'bytes': pins['file_bytes'],
                           'sha256': entry['file_sha256'], 'headerSha256': entry['manifest_sha256']}
    manifest['r6'].update(archiveManifest=entry['manifest_file'], printed=header['printed'],
                          nameCatalog=header['nameCatalog'], legacyRows='changed')
    return manifest


def lock_entry(lock_text, name, entry, size):
    """Append one input to inputs.lock.json, keeping its hand-kept layout."""
    value = {'sha256': entry['file_sha256'], 'bytes': size,
             'origin': f'Frozen parser cut with header SHA-256 {entry["manifest_sha256"]}',
             'captured': datetime.date.today().isoformat(),
             'usedBy': 'Registered archive admission, witnesses and cut comparisons'}
    marker = '\n  },\n  "collections": {'
    require(lock_text.count(marker) == 1, 'unexpected inputs.lock.json layout')
    body = json.dumps({name: value}, ensure_ascii=False, indent=2)[1:-2].replace('\n', '\n  ')
    text = lock_text.replace(marker, ',' + body + marker)
    lock = json.loads(lock_text)
    lock['inputs'][name] = value
    require(json.loads(text) == lock, 'lock entry was not inserted cleanly')
    return text


def register(args):
    name = archive_name(args.name)
    require(len(set(args.fixture)) == len(args.fixture) and all(ORACLE_ID.fullmatch(i) for i in args.fixture),
            'invalid or repeated --fixture Oracle IDs')
    registry = json.loads((FIXTURES / 'accepted-archives.json').read_bytes())
    lock_text = LOCK.read_text(encoding='utf-8')
    locked = json.loads(lock_text)['inputs']
    inputs_name = f'compile-inputs-{args.name}.json'
    require(name not in locked, f'{name} is already locked')
    require(not (FIXTURES / inputs_name).exists(), f'{inputs_name} already exists')
    archive = (args.archive or BUILDS / name).resolve()
    receipt = json.loads(archive.with_suffix('.receipt.json').read_bytes())

    entry, raw, header = verify_d0(archive, receipt)
    require(all(pin['sha256'] != entry['file_sha256'] for pin in locked.values()), 'this archive is already locked')
    require(all(a['manifest_sha256'] != entry['manifest_sha256'] for a in registry), 'this header is already registered')
    require(not (FIXTURES / entry['manifest_file']).exists(), f'{entry["manifest_file"]} already exists')
    fixture_dir = f'phase1-r7/{entry["manifest_sha256"]}'
    require(not (FIXTURES / fixture_dir).exists(), f'{fixture_dir} already exists')

    BUILDS.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.register-', dir=BUILDS) as scratch:
        staged = Path(scratch)
        provenance = json.loads((FIXTURES / 'provenance.json').read_bytes())
        pretty(staged / 'accepted-archives.json', [*registry, entry])
        pretty(staged / 'provenance.json', provenance)
        (staged / entry['manifest_file']).write_bytes(raw)

        def sim(command, *tail):
            # Both commands read the whole archive through the printed verifier.
            done = subprocess.run([str(args.sim.resolve()), 'catalog', command, '--promotion', str(archive),
                                   str(staged / 'provenance.json'), *tail], capture_output=True, check=False)
            require(done.returncode == 0, f'{command} refused the archive: {done.stderr.decode(errors="replace").strip()}')
            return json.loads(done.stdout)

        extracted = sim('extract', *args.fixture)
        verified = sim('verify')
        require(len(extracted['extracted']) == verified['verified_records'] == len(args.fixture),
                'fixture extraction or verification omitted rows')
        after = json.loads((staged / 'provenance.json').read_bytes())['records']
        before = provenance['records']
        new_rows = after[len(before):]
        require(after[:len(before)] == before, 'existing provenance rows changed')
        require({row['oracle_id'] for row in new_rows} == set(args.fixture)
                and all(row['archive'] == entry['manifest_file'] and row['file'].startswith(fixture_dir + '/')
                        for row in new_rows), 'fixture rows have the wrong identities or paths')
        pins = json.loads((staged / 'accepted-archives.json').read_bytes())
        require(pins[:-1] == registry and pins[-1]['record_sha256'] == sorted(r['record_sha256'] for r in new_rows),
                'registration altered old pins or failed to pin the new rows')
        pretty(staged / inputs_name, compile_inputs(pins[-1], header, name))
        (staged / 'inputs.lock.json').write_text(lock_entry(lock_text, name, entry, archive.stat().st_size),
                                                 encoding='utf-8')

        # Admit the bytes to the input store before any tracked file changes.
        lock = json.loads((staged / 'inputs.lock.json').read_bytes())['inputs'][name]
        pin = inputs.Pin(lock['sha256'], lock['bytes'], None)
        inputs.publish(archive, inputs.store() / pin.sha256, pin)

        files = [entry['manifest_file'], inputs_name, *(row['file'] for row in new_rows),
                 'accepted-archives.json', 'provenance.json']
        targets = [(staged / f, FIXTURES / f) for f in files] + [(staged / 'inputs.lock.json', LOCK)]
        for source, target in targets:
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target.with_name(target.name + '.archive-cut'))
        for _, target in targets:
            os.replace(target.with_name(target.name + '.archive-cut'), target)
    return {'cut': args.name, 'archive': name, 'archive_sha256': entry['file_sha256'],
            'header_sha256': entry['manifest_sha256'], 'producer_revision': entry['parser_revision'],
            'archive_rows': header['inputRecords'], 'fixtures': len(new_rows), 'compile_inputs': inputs_name}


def archive_path(value):
    if value in inputs.locked_inputs():
        return inputs.input_path(value)
    path = Path(value)
    require(path.is_file(), f'{value}: not a locked input name or a file')
    return path


def summarize(path):
    """oracleIdentity -> (name, status, astSha256, printedSha256, lines, kinds)."""
    rows = {}
    with path.open('rb') as handle:
        handle.readline()
        for raw in handle:
            row = json.loads(raw)
            lines, kinds = {}, collections.Counter()
            for face in row.get('faces') or []:
                for line in (face.get('result') or {}).get('lines') or []:
                    lines[line['text']] = lines.get(line['text'], True) and bool(line['ok'])
                    if line['ok'] and isinstance(line.get('ability'), dict):
                        kinds[line['ability'].get('kind', '?')] += 1
            rows[row['oracleIdentity']] = (row['source'].get('name', '?'), row['status'], row.get('astSha256'),
                                           row.get('printedSha256'), lines, kinds)
    return rows


def report(args):
    old, new = summarize(archive_path(args.old)), summarize(archive_path(args.new))
    statuses, kinds = collections.Counter(), collections.Counter()
    examples = collections.defaultdict(list)
    changed, parsed, failed = [], 0, 0
    for oid in sorted(old.keys() | new.keys()):
        a, b = old.get(oid), new.get(oid)
        if a is None or b is None:
            statuses['added' if a is None else 'removed'] += 1
            changed.append(oid)
            continue
        if a[1:4] == b[1:4]:
            continue
        changed.append(oid)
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
    witnesses = sorted({row['oracle_id'] for row in json.loads((FIXTURES / 'provenance.json').read_bytes())['records']}
                       & set(changed))
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / 'changed-ids.txt').write_text(''.join(f'{oid}\n' for oid in changed), encoding='utf-8')
    out = [f'# Archive cut report: {args.old} -> {args.new}', '',
           f'{len(changed)} of {len(new)} rows changed. Lines (by text) newly parsed: {parsed}; newly failed: {failed}.',
           '', '| Change | Rows | Examples |', '| --- | --- | --- |']
    out += [f'| {t} | {n} | {", ".join(examples[t])} |' for t, n in statuses.most_common()]
    out += ['', '| Ability kind (changed rows) | Net parsed lines |', '| --- | --- |']
    out += [f'| {kind} | {n:+d} |' for kind, n in sorted(kinds.items(), key=lambda kv: (-abs(kv[1]), kv[0])) if n]
    out += ['', f'Witness fixtures whose rows changed: {len(witnesses)}', *(f'- {oid}' for oid in witnesses[:50]),
            '', 'Blocker deltas on the changed rows:',
            f'`python3 scripts/blocker-probe.py run --archive NEW --only {args.out / "changed-ids.txt"}`', '']
    (args.out / 'report.md').write_text('\n'.join(out), encoding='utf-8')
    return {'changed': len(changed), 'newly_parsed_lines': parsed, 'newly_failed_lines': failed,
            'witness_fixtures_changed': len(witnesses), 'report': str(args.out / 'report.md')}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    built = commands.add_parser('build', help='write a new archive cut with this checkout\'s parser')
    built.add_argument('name')
    built.add_argument('--out', type=Path, help=f'output directory (default {BUILDS.relative_to(ROOT)})')
    registered = commands.add_parser('register', help='verify, lock and pin a built cut as the current cut')
    registered.add_argument('name')
    registered.add_argument('--archive', type=Path, help='built archive (default: the build output for NAME)')
    registered.add_argument('--fixture', action='append', required=True, help='Oracle ID of one witness row to pin')
    registered.add_argument('--sim', type=Path, required=True, help='mtg-sim built from this checkout')
    reported = commands.add_parser('report', help='rows that changed between two cuts')
    reported.add_argument('old', help='locked input name or archive path')
    reported.add_argument('new', help='locked input name or archive path')
    reported.add_argument('--out', type=Path, default=ROOT / 'generated/archive-cut-report')
    args = parser.parse_args()
    try:
        result = {'build': build, 'register': register, 'report': report}[args.command](args)
    except (ValueError, OSError, KeyError) as error:
        raise SystemExit(f'archive-cut {args.command}: {error}') from None
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
