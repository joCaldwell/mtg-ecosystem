#!/usr/bin/env python3
"""Import and resolve the frozen inputs named in inputs.lock.json."""
import argparse
import errno
from functools import cache
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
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


def current_compile_inputs(fixtures=FIXTURES):
    """The compile manifest named by the single registered cut."""
    registry = json.loads((fixtures / 'accepted-archives.json').read_bytes())
    if len(registry) != 1 or registry[0]['cut'] != 'r7':
        raise ValueError('expected one current R7 registration')
    newest = registry[0]['manifest_sha256']
    matches = [path for path in sorted(fixtures.glob('compile-inputs-*.json'))
               if json.loads(path.read_bytes()).get('archive', {}).get('headerSha256') == newest]
    if len(matches) != 1:
        raise ValueError(f'newest registered header {newest} has no unique compile inputs')
    return matches[0]


def current_archive(fixtures=FIXTURES):
    # The compile manifest pins its own archive, so an older tree's cut resolves
    # from the store after a newer snapshot replaced it in the lock.
    archive = json.loads(current_compile_inputs(fixtures).read_bytes())['archive']
    pin = Pin(archive['sha256'], archive['bytes'], None)
    path = store() / pin.sha256
    try:
        regular_file(path, pin)
    except FileNotFoundError:
        raise ValueError(f'{archive["file"]}: missing from {path.parent}; run scripts/inputs.py import for this pin') from None
    return path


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

    # Cross-filesystem cache views and normal imports stage a complete file on
    # the destination filesystem before publishing under its final name.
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


def compile_names(manifest, *, include_archive=True):
    """Select the locked files named by a registered Rust manifest."""
    data = json.loads(manifest.read_bytes())
    return [
        *([data['archive']['file']] if include_archive else []),
        Path(data['oracle']['path']).name,
        Path(data['paperEvidence']['path']).name,
        Path(data['r6']['rulesPath']).name,
    ]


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
    commands.add_parser('current-compile-inputs', help='print the compile manifest for the registered archive')
    commands.add_parser('current-archive', help='print the store path of the registered archive, by its pinned SHA-256')
    cached = commands.add_parser('materialize', help='create a named cache view for path-based readers')
    cached.add_argument('names', nargs='*')
    cached.add_argument('--out', type=Path, default=MATERIALIZED)
    cached.add_argument('--compile', type=Path, help='select the files named by a compile manifest')
    cached.add_argument('--sources-only', action='store_true', help='omit the output archive named by --compile')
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
        elif args.command == 'current-compile-inputs':
            print(current_compile_inputs())
        elif args.command == 'current-archive':
            print(current_archive())
        else:
            if args.compile and args.names:
                cached.error('provide names or --compile MANIFEST')
            if args.sources_only and not args.compile:
                cached.error('--sources-only requires --compile MANIFEST')
            names = compile_names(args.compile, include_archive=not args.sources_only) if args.compile else args.names
            print(materialize(names, args.out.absolute()))
    except (OSError, ValueError, KeyError) as error:
        parser.exit(1, f'inputs: {error}\n')


if __name__ == '__main__':
    main()
