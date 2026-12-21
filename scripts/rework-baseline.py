#!/usr/bin/env python3
"""Build sweep simulators and share one baseline per main commit and archive.

`build OUT` builds mtg-sim and compare-archive-tiers from this checkout into a
new directory OUT. `ensure [--ref REF]` returns the shared baseline for REF
(default origin/main) and the archive, creating it on first use. The baseline
is an exported source tree (git archive), the two binaries built from it, and
the whole-archive coverage receipts (with blocker-labels.tsv, see
blocker_labels.py), bulk IR artifact and tier scan. Pass its
paths to rework-sweep.py as --baseline-sim, --baseline-coverage,
--baseline-bulk and --baseline-source; the printed JSON names each one.

Both commands default to the release profile used by the sweep receipts. On
0de55a398 the dev profile produced identical coverage, catalog, tier, verify
output (only producer_build_id differs), but its sweep ran
142 s against 54 s, more than its cheaper build saves.

Baselines live in the main checkout's generated/sweep-baselines/, one
directory per commit and archive digest, so every worktree shares them. They
are reproducible caches: a baseline is written to a temporary directory and
renamed when complete, `ensure` rechecks its recorded digests, and the oldest
baselines beyond --keep (and abandoned partial builds) are pruned. The source
export gets fresh mtimes, because Cargo judges workspace crates fresh by mtime
and the shared target may hold a later commit's build. Their shared Cargo target is
generated/sweep-baselines/.target.
`ensure` also records the commit's Rust schema export for review_diff.py, which
reads it when that commit is a merge base."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from inputs import current_archive
import blocker_labels
import review_diff

ROOT = Path(__file__).resolve().parents[1]
BINARIES = {'mtg-sim': 'mtg-sim', 'tier-scan': 'examples/compare-archive-tiers'}


def git(*args, cwd=ROOT):
    return subprocess.check_output(['git', '-C', str(cwd), *args], text=True).strip()


def main_checkout():
    return Path(git('rev-parse', '--path-format=absolute', '--git-common-dir')).parent


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


@contextlib.contextmanager
def locked(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, 'w') as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield


def cargo_build(source, profile, targets, log, target=None):
    """Build `targets` from `source` with its own launcher; return the profile's output directory."""
    env = {**os.environ}
    if target:
        env['CARGO_TARGET_DIR'] = str(target)
    # Descriptor 9 holds the target lock through admission and Cargo. The
    # checkout's own target is admitted (budget and free space); a baseline's
    # shared target lies outside any checkout and is never evicted.
    admit = '' if target else 'MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check >&2; '
    command = ('lock=$(python3 -B scripts/engine-cache.py lock); mkdir -p "$(dirname -- "$lock")"; '
               f'exec 9>>"$lock"; flock 9; {admit}'
               f'cargo build --locked --profile {profile} {targets}; printenv CARGO_TARGET_DIR')
    with open(log, 'w') as stream:
        result = subprocess.run(['sh', 'scripts/engine-env.sh', 'sh', '-ec', command], cwd=source, env=env,
                                stdout=subprocess.PIPE, stderr=stream, text=True)
    if result.returncode:
        raise SystemExit(f'build failed; see {log}')
    return Path(result.stdout.strip().splitlines()[-1]) / ('debug' if profile == 'dev' else profile)


SIM_TARGETS = '-p mtg-sim --bin mtg-sim -p mtg-compiler --example compare-archive-tiers'


def server_targets(source):
    manifest = (Path(source) / 'packages/game-server/Cargo.toml').read_text()
    features = ' --features schema' if '\nschema =' in manifest else ''
    return f'-p mtg-server{features} --bin mtg-server'


def build(source, out, profile, target=None, log=None, server=False):
    """Build both binaries from `source`; copy them to `out`. With `server`, also
    build `mtg-server` with `--features schema` when defined and return its path."""
    started = time.monotonic()
    built = cargo_build(source, profile, SIM_TARGETS, log or out / 'build.log', target)
    for name, relative in BINARIES.items():
        shutil.copy2(built / relative, out / name)
    if server:
        server_log = (Path(log).with_name('server-build.log') if log else out / 'server-build.log')
        built = cargo_build(source, profile, server_targets(source), server_log, target)
    seconds = round(time.monotonic() - started, 1)
    return (seconds, built / 'mtg-server') if server else seconds


def run(command, stdout):
    with open(stdout, 'wb') as handle:
        subprocess.run([str(part) for part in command], stdout=handle, check=True)


def digests(directory):
    return {str(path.relative_to(directory)): sha256(path)
            for path in sorted(directory.rglob('*')) if path.is_file() and path.name != 'complete.json'
            and 'source' not in path.relative_to(directory).parts[:1]}


def create(head, archive, profile, base, key):
    work = Path(tempfile.mkdtemp(prefix=f'{key}.partial-', dir=base))
    try:
        source = work / 'source'
        source.mkdir()
        exported = subprocess.Popen(['git', '-C', str(ROOT), 'archive', head], stdout=subprocess.PIPE)
        subprocess.run(['tar', '-x', '-m', '-C', str(source)], stdin=exported.stdout, check=True)
        if exported.wait():
            raise SystemExit(f'git archive {head} failed')
        with locked(base / '.target.lock'):
            seconds, server = build(source, work, profile, target=base / '.target', server=True)
            store_sdk_export(head, server)
        sim = work / 'mtg-sim'
        run([sim, 'catalog', 'coverage', archive, '--out', work / 'coverage'], work / 'coverage.json')
        blocker_labels.label_coverage(work / 'coverage')
        run([sim, 'catalog', 'build-ir', archive, '--out', work / 'bulk'], work / 'bulk-build.json')
        run([work / 'tier-scan', work / 'bulk/catalog.json'], work / 'tiers.json')
        record = {'head': head, 'archive': str(archive), 'archive_sha256': sha256(archive), 'profile': profile,
                  'build_seconds': seconds, 'created': time.strftime('%FT%T%z'), 'sha256': digests(work)}
        (work / 'complete.json').write_text(json.dumps(record, indent=2) + '\n')
        work.rename(base / key)
    except BaseException:
        shutil.rmtree(work, ignore_errors=True)
        raise


def store_sdk_export(head, server):
    """Record the commit's Rust schema export, which review_diff.py reads as a merge base's."""
    review_diff.store_export(review_diff.sdk_key(head), review_diff.export_schema(server))


def prune(base, keep):
    """Remove the oldest complete baselines beyond `keep`, and abandoned partial
    directories, skipping any whose key lock is held. Lock files stay, so a
    concurrent `ensure` and this prune always contend for the same inode."""
    entries = sorted((path for path in base.iterdir() if (path / 'complete.json').is_file()),
                     key=lambda path: path.stat().st_mtime, reverse=True)
    partial = [path for path in base.glob('*.partial-*') if path.is_dir()]
    for path in entries[keep:] + partial:
        with open(base / f"{path.name.split('.partial-')[0]}.lock", 'w') as handle:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                continue
            shutil.rmtree(path)


def ensure(args):
    head = git('rev-parse', '--verify', f'{args.ref}^{{commit}}')
    archive = args.archive.resolve() if args.archive else current_archive()
    base = args.root.resolve()
    key = f'{head}-{sha256(archive)[:12]}' + ('' if args.profile == 'release' else f'-{args.profile}')
    directory = base / key
    with locked(base / f'{key}.lock'):
        if (directory / 'complete.json').is_file():
            record = json.loads((directory / 'complete.json').read_text())
            if digests(directory) != record['sha256']:
                raise SystemExit(f'{directory} no longer matches its complete.json digests; remove it to rebuild')
            os.utime(directory)
            if not review_diff.cached_sdk_export(head):
                # A baseline made before the export was recorded: build only the server.
                # Fresh mtimes, as in `create`: the shared target may hold a later commit's build.
                now = time.time()
                for path in (directory / 'source').rglob('*'):
                    os.utime(path, (now, now), follow_symlinks=False)
                with locked(base / '.target.lock'):
                    built = cargo_build(directory / 'source', args.profile, SERVER_TARGETS,
                                        directory / 'source/server-build.log', base / '.target')
                    store_sdk_export(head, built / 'mtg-server')
        else:
            create(head, archive, args.profile, base, key)
    prune(base, args.keep)
    print(json.dumps({'directory': str(directory), 'head': head, 'sim': str(directory / 'mtg-sim'),
                      'tier_scan': str(directory / 'tier-scan'), 'coverage': str(directory / 'coverage'),
                      'bulk': str(directory / 'bulk'), 'source': str(directory / 'source'),
                      'tiers': str(directory / 'tiers.json')}, indent=2))


def build_here(args):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    status = git('status', '--porcelain')
    seconds = build(ROOT, out, args.profile)
    record = {'head': git('rev-parse', 'HEAD'), 'clean': not status, 'profile': args.profile, 'build_seconds': seconds,
              'sha256': {name: sha256(out / name) for name in BINARIES}}
    (out / 'build.json').write_text(json.dumps(record, indent=2) + '\n')
    print(json.dumps({'sim': str(out / 'mtg-sim'), 'tier_scan': str(out / 'tier-scan'), **record}, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    shared = argparse.ArgumentParser(add_help=False)
    shared.add_argument('--profile', default='release', choices=['release', 'dev'])
    built = commands.add_parser('build', parents=[shared], help='build this checkout\'s sweep binaries into OUT')
    built.add_argument('out', type=Path)
    ensured = commands.add_parser('ensure', parents=[shared], help='print (creating if needed) the shared baseline')
    ensured.add_argument('--ref', default='origin/main')
    ensured.add_argument('--archive', type=Path)
    ensured.add_argument('--root', type=Path, default=main_checkout() / 'generated/sweep-baselines')
    ensured.add_argument('--keep', type=int, default=6, help='complete baselines to retain (default 6)')
    args = parser.parse_args()
    (ensure if args.command == 'ensure' else build_here)(args)


if __name__ == '__main__':
    main()
