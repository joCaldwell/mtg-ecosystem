#!/usr/bin/env python3
"""Import and resolve the frozen inputs named in inputs.lock.json."""
import argparse
import errno
import fcntl
from functools import cache
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / 'packages/game-engine/tests/fixtures'
MATERIALIZED = ROOT / 'generated' / 'inputs'
TARGET_DECKS = ROOT / 'packages/game-engine/rl/data/phase1-target-decks.json'


class Pin(NamedTuple):
    sha256: str
    size: int
    legacy_path: Path | None


def relative_path(value):
    path = Path(value)
    if path.is_absolute() or not path.parts or '..' in path.parts:
        raise ValueError(f'unsafe input path: {value}')
    return path


@cache
def locked_inputs():
    lock = json.loads((ROOT / 'inputs.lock.json').read_bytes())
    if lock['schemaVersion'] != 1:
        raise ValueError('unsupported inputs.lock.json schema version')
    pins = {}

    def add(name, digest, size, legacy_path):
        name = relative_path(name).as_posix()
        if name in pins or not re.fullmatch(r'[0-9a-f]{64}', digest) or type(size) is not int or size <= 0:
            raise ValueError(f'invalid or duplicate pin: {name}')
        pins[name] = Pin(digest, size, relative_path(legacy_path) if legacy_path else None)

    for name, entry in lock['inputs'].items():
        add(name, entry['sha256'], entry['bytes'], entry.get('legacyPath'))
    for group, entry in lock['collections'].items():
        legacy = relative_path(entry['legacyPath']) if 'legacyPath' in entry else None
        for name, (digest, size) in entry['files'].items():
            member = relative_path(name)
            add(relative_path(group) / member, digest, size, legacy / member if legacy else None)
    return pins


def store():
    base = os.environ.get('MTG_INPUT_STORE') or Path.home() / '.local/share/mtg-ecosystem/inputs'
    base = Path(base).expanduser().resolve()
    if base.is_relative_to(ROOT):
        raise ValueError('MTG_INPUT_STORE must be outside the checkout')
    return base / 'sha256'


def archive_cache_dir():
    base = os.environ.get('MTG_ARCHIVE_CACHE') or Path.home() / '.local/share/mtg-ecosystem/archive-cache'
    return Path(base).expanduser().resolve()


def regular_file(path, pin):
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_size != pin.size:
        raise ValueError(f'{path}: expected a regular file of {pin.size} bytes')
    return info


def verify_file(path, pin):
    regular_file(path, pin)
    with path.open('rb') as handle:
        actual = hashlib.file_digest(handle, 'sha256').hexdigest()
    if actual != pin.sha256:
        raise ValueError(f'{path}: SHA-256 mismatch (expected {pin.sha256}, got {actual})')


def input_path(name):
    pin = locked_inputs()[name]
    path = store() / pin.sha256
    try:
        regular_file(path, pin)
    except FileNotFoundError:
        raise ValueError(f'{name}: missing from {path.parent}; run scripts/inputs.py import for this pin') from None
    return path


def locked_by_prefix(prefix, suffix):
    matches = [name for name in locked_inputs() if name.startswith(prefix) and name.endswith(suffix)]
    if len(matches) != 1:
        raise ValueError(f'expected one locked input matching {prefix}*{suffix}, found {len(matches)}')
    return matches[0]


def current_archive_name():
    return locked_by_prefix('oracle-ast-', '.jsonl')


def current_archive():
    """Return the store path for the locked batch parser archive in inputs.lock.json."""
    return input_path(current_archive_name())


def parser_identity():
    """Return (parser_source_sha256, printed_generator_sha256) matching scripts/archive-r7.ts."""
    done = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', '-e',
         'import { sourceDigest } from "./scripts/validate-parser.ts"; '
         'import { printedIdentity } from "./scripts/generate-rust-ast.ts"; '
         'console.log(JSON.stringify({parser: sourceDigest(["scripts/archive-r7.ts"]), '
         'generator: printedIdentity().generatorSha256}));'],
        cwd=ROOT, capture_output=True, text=True, check=True,
    )
    data = json.loads(done.stdout)
    return data['parser'], data['generator']


def header_matches(archive_path, parser_sha, generator_sha, oracle_sha, paper_sha, rules_sha):
    try:
        with archive_path.open('rb') as handle:
            line = handle.readline(1024 * 1024 + 1)
        if not line.endswith(b'\n'):
            return False
        header = json.loads(line)
        return (
            header.get('schemaVersion') == 5
            and header.get('cut') == 'r7'
            and header.get('parser', {}).get('sourceSha256') == parser_sha
            and header.get('printed', {}).get('generatorSha256') == generator_sha
            and header.get('corpus', {}).get('sha256') == oracle_sha
            and header.get('paperEvidence', {}).get('sha256') == paper_sha
            and header.get('rules', {}).get('sha256') == rules_sha
        )
    except (OSError, ValueError, KeyError):
        return False


def ensure_archive():
    """Return an archive built with this checkout's parser, generator and locked sources.

    Returns the locked batch archive from inputs.lock.json when its parser,
    printed-generator and source hashes match. Otherwise builds and caches a
    fresh standalone archive from the locked Scryfall, paper-evidence and rules
    inputs so a release between a parser merge and the next batch cut never
    ships stale or missing cards.
    """
    pins = locked_inputs()
    oracle_name = locked_by_prefix('oracle-source-', '.json')
    paper_name = locked_by_prefix('paper-printing-evidence-', '.json')
    rules_name = locked_by_prefix('ComprehensiveRules-', '.txt')
    oracle_sha = pins[oracle_name].sha256
    paper_sha = pins[paper_name].sha256
    rules_sha = pins[rules_name].sha256
    parser_sha, generator_sha = parser_identity()

    try:
        locked = current_archive()
        if header_matches(locked, parser_sha, generator_sha, oracle_sha, paper_sha, rules_sha):
            return locked
    except ValueError:
        pass

    cache_key = hashlib.sha256(
        f'{parser_sha}\0{generator_sha}\0{oracle_sha}\0{paper_sha}\0{rules_sha}'.encode()
    ).hexdigest()
    cache = archive_cache_dir()
    cache.mkdir(parents=True, exist_ok=True)
    cached = cache / f'oracle-ast-{cache_key[:16]}.jsonl'
    if cached.is_file() and header_matches(cached, parser_sha, generator_sha, oracle_sha, paper_sha, rules_sha):
        return cached

    with (cache / f'.{cache_key[:16]}.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if cached.is_file() and header_matches(cached, parser_sha, generator_sha, oracle_sha, paper_sha, rules_sha):
            return cached
        with tempfile.TemporaryDirectory(dir=cache, prefix='.build-') as tmp:
            built = Path(tmp) / 'oracle-ast.jsonl'
            done = subprocess.run(
                ['sh', 'scripts/engine-env.sh', 'node', '--max-old-space-size=8192',
                 'scripts/archive-parser.ts', '--output', str(built)],
                cwd=ROOT, capture_output=True, text=True, check=False,
            )
            if done.returncode != 0:
                raise ValueError(f'on-demand archive build failed: {done.stderr.strip()}')
            os.replace(built, cached)
    return cached


def select_names(names, pins):
    if not names:
        return list(pins)
    selected = {}
    for name in names:
        matches = [pin for pin in pins if pin == name or pin.startswith(f'{name}/')]
        if not matches:
            raise ValueError(f'{name}: unknown input name')
        selected.update(dict.fromkeys(matches))
    return list(selected)


def publish(source, destination, pin, *, hardlink_only=False, copy=False):
    """Publish a regular file without replacing an existing name."""
    source_info = regular_file(source, pin)
    destination.parent.mkdir(parents=True, exist_ok=True)
    try:
        if not copy:
            os.link(source, destination, follow_symlinks=False)
            return
    except FileExistsError:
        pass
    except OSError as error:
        if hardlink_only or error.errno != errno.EXDEV:
            raise
        copy = True

    if not copy or os.path.lexists(destination):
        if not os.path.samestat(source_info, regular_file(destination, pin)):
            verify_file(destination, pin)
        return

    with tempfile.NamedTemporaryFile(dir=destination.parent) as staged:
        temporary = Path(staged.name)
        shutil.copyfile(source, temporary)
        verify_file(temporary, pin)
        try:
            os.link(temporary, destination)
        except FileExistsError:
            verify_file(destination, pin)


def import_pin(name, source, *, link=False):
    pin = locked_inputs()[name]
    verify_file(source, pin)
    destination = store() / pin.sha256
    publish(source, destination, pin, hardlink_only=link, copy=not link)
    print(f'{name} -> {destination}')


def materialize(names, output):
    if output.is_symlink():
        raise ValueError(f'{output}: cache directory must not be a symlink')
    if output == MATERIALIZED and output.parent.is_symlink():
        raise ValueError(f'{output.parent}: cache directory must not be a symlink')
    pins = locked_inputs()
    for name in select_names(names, pins):
        source = input_path(name)
        destination = output / name
        for parent in destination.relative_to(output).parents:
            if (output / parent).is_symlink():
                raise ValueError(f'{output / parent}: cache directory must not be a symlink')
        publish(source, destination, pins[name])
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    imported = commands.add_parser('import', help='admit exact bytes to the store')
    imported.add_argument('file', nargs='?', type=Path)
    imported.add_argument('--name', help='locked name (defaults to the file basename)')
    imported.add_argument('--from-checkout', type=Path, help='hard-link all pins from the legacy layout')
    checked = commands.add_parser('verify', help='hash stored inputs')
    checked.add_argument('names', nargs='*')
    located = commands.add_parser('path', help='print the store path for a named pin')
    located.add_argument('name')
    commands.add_parser('current-archive', help='print the store path of the locked batch archive')
    commands.add_parser('ensure-archive', help='print a current archive matching this parser, building on demand if stale')
    cached = commands.add_parser('materialize', help='create a named cache view for path-based readers')
    cached.add_argument('names', nargs='*')
    cached.add_argument('--out', type=Path, default=MATERIALIZED)
    args = parser.parse_args()
    try:
        pins = locked_inputs()
        if args.command == 'import':
            if args.from_checkout and not (args.file or args.name):
                for name, pin in pins.items():
                    if pin.legacy_path:
                        source = args.from_checkout / pin.legacy_path
                        if os.path.lexists(source):
                            import_pin(name, source, link=True)
                        else:
                            verify_file(input_path(name), pin)
            elif args.file and not args.from_checkout:
                import_pin(args.name or args.file.name, args.file)
            else:
                imported.error('provide FILE [--name NAME] or --from-checkout DIR')
        elif args.command == 'verify':
            names = select_names(args.names, pins)
            for name in names:
                verify_file(input_path(name), pins[name])
            print(f'Verified {len(names)} input files')
        elif args.command == 'path':
            print(input_path(args.name))
        elif args.command == 'current-archive':
            print(current_archive())
        elif args.command == 'ensure-archive':
            print(ensure_archive())
        else:
            print(materialize(args.names, args.out.absolute()))
    except (OSError, ValueError, KeyError) as error:
        parser.exit(1, f'inputs: {error}\n')


if __name__ == '__main__':
    main()
