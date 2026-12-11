#!/usr/bin/env python3
"""Build, register and compare parser archive cuts.

  build NAME [--oracle LOCKED --paper-evidence LOCKED]
                          parse the registered (or the named locked) Oracle
                          snapshot with this checkout's parser into a new
                          generated/archive-cuts/ file
  register NAME --fixture ID... --sim SIM
                          verify a built cut on every row and install it as
                          the sole registration with re-extracted witnesses
  report OLD NEW          list the rows whose status, AST or printed evidence
                          changed between two cuts

A registered archive is immutable: register refuses a name, archive or header
that is already locked or registered, and never rewrites a pinned cut. The
writer is scripts/archive-parser.ts. D0 checks every row against the current
registered archive. The native compiler verifies all printed evidence, pins
the selected witnesses and regenerates the reviewed catalogs before install.
Use the retired archive's explicit store path to compare after promotion.
"""

import argparse
import collections
import fcntl
import hashlib
import json
import os
import re
import shlex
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
# Fixture sets, each with its own archive pins, provenance and cards/.
FIXTURE_SETS = (FIXTURES, FIXTURES / 'witness-only')
ORACLE_ID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}')
# The writer's own sources; a build must come from a committed parser.
PARSER_SOURCES = ['packages/oracle-parser', 'scripts/archive-parser.ts', 'scripts/archive-r7.ts', 'scripts/lib',
                  'scripts/build-paper-evidence.ts', 'scripts/generate-rust-ast.ts', 'scripts/ingest-scryfall.ts',
                  'scripts/validate-parser.ts']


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


def git(*args):
    return subprocess.run(['git', *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()


def build(args):
    output = (args.out or BUILDS).resolve() / archive_name(args.name)
    receipt = output.with_suffix('.receipt.json')
    require(archive_name(args.name) not in inputs.locked_inputs(), f'{output.name} is already a locked input')
    require(not os.path.lexists(output) and not os.path.lexists(receipt), f'{output} already exists')
    require(not git('status', '--porcelain', '--untracked-files=all', '--', *PARSER_SOURCES),
            'commit the parser first: the registered producer revision must reproduce this cut')
    revision = git('rev-parse', 'HEAD')
    checks = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', '--test', 'packages/oracle-parser/test/printed-capture.test.ts'],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(checks.returncode == 0,
            f'printed producer tests failed:\n{checks.stdout}{checks.stderr}'.rstrip())
    require(revision == git('rev-parse', 'HEAD')
            and not git('status', '--porcelain', '--untracked-files=all', '--', *PARSER_SOURCES),
            'parser sources changed during printed producer tests')
    require(bool(args.oracle) == bool(args.paper_evidence), '--oracle and --paper-evidence go together')
    # A new source is read only from the input store, by its locked name.
    sources = ['--input', str(inputs.input_path(args.oracle)),
               '--paper-evidence', str(inputs.input_path(args.paper_evidence))] if args.oracle else []
    output.parent.mkdir(parents=True, exist_ok=True)
    done = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', '--max-old-space-size=8192', 'scripts/archive-parser.ts',
         *sources, '--output', str(output)],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(done.returncode == 0, f'archive writer failed: {done.stderr.strip()}')
    try:
        require(revision == git('rev-parse', 'HEAD'), 'checkout revision changed during build')
        require(not git('status', '--porcelain', '--untracked-files=all', '--', *PARSER_SOURCES),
                'parser sources changed during build')
        report = {**json.loads(done.stdout), 'producerRevision': revision}
        with tempfile.NamedTemporaryFile(dir=output.parent, mode='w', encoding='utf-8') as handle:
            handle.write(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
            handle.flush()
            os.link(handle.name, receipt)
    except BaseException:
        output.unlink()
        raise
    return {'archive': os.path.relpath(output, ROOT), 'receipt': os.path.relpath(receipt, ROOT),
            'sha256': report['registryEntry']['file_sha256'], 'd0': report['d0']['status'], 'producer_revision': revision}


def verify_d0(archive, receipt):
    """Re-run D0 on the built file and require it to match the build receipt."""
    done = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', 'scripts/archive-parser.ts',
         '--verify-candidate', str(archive.resolve())],
        cwd=ROOT, capture_output=True, text=True, check=False)
    require(done.returncode == 0, f'D0 verification failed: {done.stderr.strip()}')
    verified = json.loads(done.stdout)
    require(verified['status'] == 'candidate' and verified['d0']['status'] == 'passed',
            'D0 did not pass with listed changes')
    entry = {**verified['registryEntry'], 'parser_revision': receipt['producerRevision']}
    require(receipt == {**verified, 'producerRevision': receipt['producerRevision']},
            'the archive or its predecessor differs from its build receipt')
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
    predecessor = manifest['archive']
    require(header['baseline'] == {'cut': 'r7', 'fileSha256': predecessor['sha256'],
                                   'manifestSha256': predecessor['headerSha256']},
            'archive baseline does not match the current registration')
    for role, field in [('oracle', 'corpus'), ('paperEvidence', 'paperEvidence')]:
        source = header[field]
        require(Path(source['snapshotFile']).name == source['snapshotFile'], f'invalid {role} snapshot name')
        pin = inputs.locked_inputs().get(source['snapshotFile'])
        require(pin is not None and (pin.sha256, pin.size) == (source['sha256'], source['bytes']),
                f'{role} snapshot {source["snapshotFile"]} is not a locked input')
        manifest[role].update(path=(Path(manifest[role]['path']).parent / source['snapshotFile']).as_posix(),
                              bytes=source['bytes'], sha256=source['sha256'])
    pins = entry['r6']
    manifest['oracle']['canonicalRecordsSha256'] = pins['canonical_records_sha256']
    manifest['scope'] = header['scope']
    manifest['rules'] = {field: header['rules'][field] for field in ('edition', 'sha256')}
    # The compiler reads the rules text the cut was written with.
    rules = [name for name, pin in inputs.locked_inputs().items() if pin.sha256 == header['rules']['sha256']]
    require(len(rules) == 1, 'the archive rules are not exactly one locked input')
    manifest['r6']['rulesPath'] = (Path(manifest['r6']['rulesPath']).parent / rules[0]).as_posix()
    manifest['reader'] = {'revision': entry['parser_revision'], 'sourceSha256': entry['parser_source_sha256']}
    manifest['archive'] = {'file': archive_file, 'schemaVersion': header['schemaVersion'], 'bytes': pins['file_bytes'],
                           'sha256': entry['file_sha256'], 'headerSha256': entry['manifest_sha256']}
    manifest['r6'].update(archiveManifest=entry['manifest_file'], printed=header['printed'],
                          nameCatalog=header['nameCatalog'], legacyRows='changed')
    return manifest


def replace_lock_entry(lock, old_name, name, entry, date):
    """Replace the predecessor lock entry while retaining all other pins."""
    value = {'sha256': entry['file_sha256'], 'bytes': entry['r6']['file_bytes'],
             'origin': f'Frozen parser cut with header SHA-256 {entry["manifest_sha256"]}',
             'captured': date,
             'usedBy': 'Registered archive admission, witnesses and cut comparisons'}
    require(old_name in lock['inputs'] and name not in lock['inputs'], 'invalid predecessor or candidate lock entry')
    lock['inputs'] = {(name if key == old_name else key): (value if key == old_name else pin)
                      for key, pin in lock['inputs'].items()}
    return lock


def register(args):
    name = archive_name(args.name)
    require(len(set(args.fixture)) == len(args.fixture) and all(ORACLE_ID.fullmatch(i) for i in args.fixture),
            'invalid or repeated --fixture Oracle IDs')
    BUILDS.mkdir(parents=True, exist_ok=True)
    # Serialize registration in this checkout, including reads of the registry and lock.
    with (BUILDS / '.register.lock').open('a') as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        return register_cut(args, name)


def register_cut(args, name):
    [predecessor] = json.loads((FIXTURES / 'accepted-archives.json').read_bytes())
    lock = json.loads(LOCK.read_bytes())
    locked = lock['inputs']
    inputs_name = f'compile-inputs-{args.name}.json'
    require(name not in locked, f'{name} is already locked')
    predecessor_inputs = inputs.current_compile_inputs()
    predecessor_name = json.loads(predecessor_inputs.read_bytes())['archive']['file']
    require(not os.path.lexists(FIXTURES / inputs_name), f'{inputs_name} already exists')
    archive = (args.archive or BUILDS / name).resolve()
    receipt = json.loads(archive.with_suffix('.receipt.json').read_bytes())

    entry, raw, header = verify_d0(archive, receipt)
    require(all(pin['sha256'] != entry['file_sha256'] for pin in locked.values()), 'this archive is already locked')
    require(predecessor['manifest_sha256'] != entry['manifest_sha256'], 'this header is already registered')
    require(not os.path.lexists(FIXTURES / entry['manifest_file']), f'{entry["manifest_file"]} already exists')
    revision = entry['parser_revision']
    producer_date = git('show', '-s', '--format=%cs', revision)
    require(not git('diff', '--name-only', revision, '--', *PARSER_SOURCES)
            and not git('ls-files', '--others', '--exclude-standard', '--', *PARSER_SOURCES),
            'the build receipt does not name the committed parser in this checkout')
    manifest = compile_inputs(entry, header, name)

    with tempfile.TemporaryDirectory(prefix='.register-', dir=BUILDS) as scratch:
        staged = Path(scratch)

        def sim(*command):
            done = subprocess.run([str(args.sim.resolve()), 'catalog', *map(str, command)],
                                  capture_output=True, check=False)
            require(done.returncode == 0, f'{command[0]} refused the archive: {done.stderr.decode(errors="replace").strip()}')
            return json.loads(done.stdout)

        # Every fixture set pinning the predecessor moves to the new cut in
        # this one install, or registration refuses before writing anything.
        sets = [(root, *predecessor_set(root, predecessor)) for root in FIXTURE_SETS]
        claimed = [i for _, _, before in sets for i in before]
        require(len(claimed) == len(set(claimed)) and not set(args.fixture) & set(claimed),
                'fixture sets overlap or a new witness is already pinned')
        changes = {row['sourceIndex'] + 2 for row in receipt['changedRows']}
        card_updates, set_updates = {}, {}
        for root, provenance, before in sets:
            out = staged / root.relative_to(FIXTURES)
            out.mkdir(exist_ok=True)
            ids = sorted(before.keys() | (set(args.fixture) if root == FIXTURES else set()))
            pretty(out / 'accepted-archives.json', [entry])
            pretty(out / 'provenance.json', {**provenance, 'rules_edition': header['rules']['edition'],
                                              'rules_sha256': header['rules']['sha256'], 'records': []})
            (out / entry['manifest_file']).write_bytes(raw)
            extracted = sim('extract', '--promotion', archive, out / 'provenance.json', *ids)
            verified = sim('verify', '--promotion', archive, out / 'provenance.json')
            require(len(extracted['extracted']) == verified['verified_records'] == len(ids),
                    'fixture extraction or verification omitted rows')
            rows = json.loads((out / 'provenance.json').read_bytes())['records']
            require({row['oracle_id'] for row in rows} == set(ids)
                    and all(row['archive'] == entry['manifest_file'] and row['file'] == f"cards/{row['oracle_id']}.json"
                            for row in rows), 'fixture rows have the wrong identities or paths')
            [pinned] = json.loads((out / 'accepted-archives.json').read_bytes())
            require(pinned == {**entry, 'record_sha256': sorted(row['record_sha256'] for row in rows)},
                    'registration altered the staged archive or failed to pin the new rows')
            for row in rows:
                target = root / row['file']
                source = out / row['file']
                prior = before.get(row['oracle_id'])
                if prior is None:
                    require(not os.path.lexists(target), f'untracked witness already exists: {target}')
                    card_updates[target] = source
                    continue
                require(sha(target.read_bytes().removesuffix(b'\n')) == prior['record_sha256'],
                        f'predecessor fixture bytes differ from provenance: {target}')
                if source.read_bytes() != target.read_bytes():
                    require(row['archive_line'] in changes, f'witness change was not listed by D0: {target}')
                    card_updates[target] = source
            if root == FIXTURES:
                fixtures = len(rows)
            set_updates |= {
                root / entry['manifest_file']: out / entry['manifest_file'],
                root / predecessor['manifest_file']: None,
                root / 'provenance.json': out / 'provenance.json',
                root / 'accepted-archives.json': out / 'accepted-archives.json',
            }

        # Every definition embeds the archive and parser identities, so each
        # catalog is regenerated even if its witness records kept their bytes.
        goldens = {}
        catalog_dir = staged / 'catalogs'
        catalog_dir.mkdir()
        for catalog in sorted((FIXTURES / 'catalogs').glob('*.json')):
            staged_catalog = catalog_dir / catalog.name
            shutil.copyfile(catalog, staged_catalog)
            definition = json.loads(catalog.read_bytes())
            for field in ('expected_ir', 'expected_digest'):
                output = (catalog_dir / definition[field]).resolve()
                require(output.is_relative_to(staged) and output not in goldens.values()
                        and not output.exists(), f'invalid catalog golden path: {definition[field]}')
                output.parent.mkdir(parents=True, exist_ok=True)
                goldens[FIXTURES / output.relative_to(staged)] = output
            sim('build', '--promotion', staged_catalog)

        pretty(staged / inputs_name, manifest)
        pretty(staged / 'inputs.lock.json', replace_lock_entry(lock, predecessor_name, name, entry, producer_date))

        # The content-addressed store is independent of the editable output
        # and the transaction. Retired bytes remain available by explicit path.
        pin = inputs.Pin(entry['file_sha256'], entry['r6']['file_bytes'], None)
        inputs.publish(archive, inputs.store() / pin.sha256, pin, copy=True)
        updates = {
            FIXTURES / entry['manifest_file']: staged / entry['manifest_file'],
            FIXTURES / inputs_name: staged / inputs_name,
            **card_updates, **goldens,
            predecessor_inputs: None,
            LOCK: staged / 'inputs.lock.json',
            **set_updates,
        }
        install_registration(staged, updates)
    return {'cut': args.name, 'archive': name, 'archive_sha256': entry['file_sha256'],
            'header_sha256': entry['manifest_sha256'], 'producer_revision': entry['parser_revision'],
            'archive_rows': header['inputRecords'], 'fixtures': fixtures, 'compile_inputs': inputs_name}


def predecessor_set(root, predecessor):
    """A fixture set's provenance and rows by Oracle ID, refused unless every
    pin names the predecessor archive."""
    [pinned] = json.loads((root / 'accepted-archives.json').read_bytes())
    require({**pinned, 'record_sha256': []} == {**predecessor, 'record_sha256': []}
            and (root / predecessor['manifest_file']).read_bytes()
            == (FIXTURES / predecessor['manifest_file']).read_bytes(),
            f'{root} pins another archive than the predecessor')
    provenance = json.loads((root / 'provenance.json').read_bytes())
    before = {row['oracle_id']: row for row in provenance['records']}
    require(len(before) == len(provenance['records']) and all(
        ORACLE_ID.fullmatch(i) and row['file'] == f'cards/{i}.json' and row['archive'] == predecessor['manifest_file']
        for i, row in before.items()), f'{root} provenance is not a flat current-cut witness set')
    require(sorted(row['record_sha256'] for row in before.values()) == pinned['record_sha256'],
            f'{root} fixture pins disagree with provenance')
    return provenance, before


def install_registration(staged, updates):
    """Back up every target before replacing, removing or adding any file."""
    backups = {}
    for index, target in enumerate(updates):
        if os.path.lexists(target):
            require(target.is_file() and not target.is_symlink(), f'not a regular registration file: {target}')
            backup = staged / f'{index}.before'
            shutil.copy2(target, backup)
            backups[target] = backup
    installed = []
    try:
        for target, source in updates.items():
            if source is None:
                target.unlink()
            else:
                os.replace(source, target)
            installed.append(target)
    except BaseException:
        for target in reversed(installed):
            if target in backups:
                os.replace(backups[target], target)
            else:
                target.unlink()
        raise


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
    witnesses = sorted({row['oracle_id'] for row in json.loads((FIXTURES / 'provenance.json').read_bytes())['records']}
                       & changed)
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
    built = commands.add_parser('build', help='write a new archive cut with this checkout\'s parser')
    built.add_argument('name')
    built.add_argument('--out', type=Path, help=f'output directory (default {BUILDS.relative_to(ROOT)})')
    built.add_argument('--oracle', help='locked Oracle Cards snapshot name to read instead of the registered one')
    built.add_argument('--paper-evidence', help='locked paper-printing evidence name to read with --oracle')
    registered = commands.add_parser('register', help='verify, lock and pin a built cut as the current cut')
    registered.add_argument('name')
    registered.add_argument('--archive', type=Path, help='built archive (default: the build output for NAME)')
    registered.add_argument('--fixture', action='append', default=[], help='Oracle ID of an additional witness row to pin')
    registered.add_argument('--sim', type=Path, required=True, help='mtg-sim built from this checkout')
    reported = commands.add_parser('report', help='rows that changed between two cuts')
    reported.add_argument('old', help='locked input name or archive path')
    reported.add_argument('new', help='locked input name or archive path')
    reported.add_argument('--out', type=Path, default=ROOT / 'generated/archive-cut-report')
    args = parser.parse_args()
    try:
        result = {'build': build, 'register': register, 'report': report}[args.command](args)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as error:
        raise SystemExit(f'archive-cut {args.command}: {error}') from None
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
