#!/usr/bin/env python3
"""Content-keyed engine guards: python3 -B scripts/check-cached.py format|generated-ast

Each guard's verdict depends only on the bytes it reads and its tool versions.
The key hashes all of them; a pass is recorded under the deletable
generated/check-cache/ and an unchanged key reuses it. Failures are never
recorded. A miss runs the same check the engine driver ran before:
`cargo fmt --all -- --check` (one `cargo fmt -p` per workspace member, run
concurrently) or `node scripts/generate-rust-ast.ts --check`.
"""

import hashlib
import json
import os
import subprocess
import sys
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / 'generated/check-cache'
SKIP = {'.git', 'node_modules', 'target', 'generated'}


def tool(*command):
    return subprocess.run(command, cwd=ROOT, capture_output=True, text=True, check=True).stdout


def walk(top, keep):
    for directory, children, files in os.walk(ROOT / top):
        children[:] = sorted(child for child in children if child not in SKIP)
        yield from (Path(directory, name) for name in sorted(files) if keep(name))


def key(versions, files):
    digest = hashlib.sha256(Path(__file__).read_bytes())
    digest.update(json.dumps(versions).encode())
    for path in files:
        name = path.relative_to(ROOT) if path.is_relative_to(ROOT) else path
        digest.update(b'\0' + str(name).encode() + b'\0')
        digest.update(path.read_bytes() if path.exists() else b'missing')
    return digest.hexdigest()


def members():
    workspace = tomllib.loads((ROOT / 'Cargo.toml').read_text())['workspace']['members']
    return [tomllib.loads((ROOT / member / 'Cargo.toml').read_text())['package']['name'] for member in workspace]


def format_inputs():
    # rustfmt reads Rust sources (any of them may be a `#[path]` module) and its
    # config; Cargo manifests choose crate roots and editions.
    configs = ('Cargo.toml', 'rustfmt.toml', '.rustfmt.toml')
    files = list(walk('.', lambda name: name.endswith('.rs') or name in configs))
    user = Path(os.environ.get('XDG_CONFIG_HOME', Path.home() / '.config'), 'rustfmt')
    files += [user / 'rustfmt.toml', user / '.rustfmt.toml', ROOT / 'rust-toolchain.toml']
    return [tool('rustfmt', '--version')], files


def format_check():
    # Equivalent to `cargo fmt --all` here: every package is a workspace member.
    with ThreadPoolExecutor(max_workers=8) as pool:
        runs = list(pool.map(lambda name: subprocess.run(['cargo', 'fmt', '-p', name, '--', '--check'], cwd=ROOT, capture_output=True, text=True), members()))
    for run in runs:
        sys.stdout.write(run.stdout)
        sys.stderr.write(run.stderr)
    return max(run.returncode for run in runs)


def generated_ast_inputs():
    # The generator type-checks ast.ts (with every visible @types package),
    # reads parser sources, its legacy pin and compares three committed outputs.
    files = [ROOT / 'scripts/generate-rust-ast.ts', ROOT / 'scripts/generate-rust-ast.legacy-decoder.sha256',
             ROOT / 'node_modules/typescript/package.json']
    files += walk('packages/oracle-parser/src', lambda name: True)
    files += walk('node_modules/@types', lambda name: name == 'package.json')
    files += [ROOT / 'packages/game-engine/crates/oracle-ast/src' / name for name in ('generated.rs', 'printed.rs', 'vocab.rs')]
    return [tool('node', '--version')], files


def generated_ast_check():
    return subprocess.run(['node', 'scripts/generate-rust-ast.ts', '--check'], cwd=ROOT).returncode


GUARDS = {'format': (format_inputs, format_check), 'generated-ast': (generated_ast_inputs, generated_ast_check)}


def main(name):
    inputs, check = GUARDS[name]
    expected = key(*inputs())
    record = CACHE / f'{name}.json'
    try:
        if json.loads(record.read_text())['key'] == expected:
            print(f'{name}: unchanged inputs {expected[:16]} passed before; reused')
            return 0
    except (OSError, ValueError, KeyError):
        pass
    code = check()
    if code == 0:
        CACHE.mkdir(parents=True, exist_ok=True)
        temporary = record.with_suffix(f'.{os.getpid()}.tmp')
        temporary.write_text(json.dumps({'key': expected}) + '\n')
        temporary.replace(record)
    return code


if __name__ == '__main__':
    if len(sys.argv) != 2 or sys.argv[1] not in GUARDS:
        sys.exit(f'usage: check-cached.py {"|".join(GUARDS)}')
    sys.exit(main(sys.argv[1]))
