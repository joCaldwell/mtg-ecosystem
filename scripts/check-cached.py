#!/usr/bin/env python3
"""Engine guards that reuse a stored pass:
python3 -B scripts/check-cached.py format|generated-ast|parser-typecheck

A keyed guard's verdict depends only on the bytes it reads and its tool
versions. The key hashes all of them before the check and again after it; a
pass is recorded under the deletable generated/check-cache/ only when both agree
(an edit during the check, later reverted, must not stamp a state the check
never saw), and an unchanged key reuses it. Failures are never recorded. A miss
runs the same check the engine driver ran before: `cargo fmt --all -- --check`
(one `cargo fmt -p` per workspace member, run concurrently) or
`node scripts/generate-rust-ast.ts --check`. parser-typecheck's stored pass is
tsc's incremental build info under generated/typescript/.

The final pre-merge gate sets MTG_ENGINE_GATE_NO_CACHE=1 (the switch the gate's
own stamps honour): every guard then runs its full check and no record is read
or written.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / 'generated/check-cache'
# Only the top-level caches are skipped, so a nested `generated/` or `target/`
# Rust module stays keyed. node_modules is skipped at any depth: npm trees hold
# no workspace Rust and installed application trees are large.
TOP_LEVEL_SKIP = {'.git', 'target', 'generated'}


def no_cache():
    return os.environ.get('MTG_ENGINE_GATE_NO_CACHE') == '1'


def tool(*command):
    return subprocess.run(command, cwd=ROOT, capture_output=True, text=True, check=True).stdout


def walk(top, keep):
    for directory, children, files in os.walk(ROOT / top):
        top_level = Path(directory) == ROOT
        children[:] = sorted(child for child in children
                             if child != 'node_modules' and not (top_level and child in TOP_LEVEL_SKIP))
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
    # rustfmt reads Rust sources (any of them may be a `#[path]` module) and the
    # nearest rustfmt config above each file, falling back to ancestors of the
    # repository and the home directory. The committed root rustfmt.toml ends
    # every lookup inside the repository, where the walk keys each config.
    if not (ROOT / 'rustfmt.toml').is_file():
        raise SystemExit('rustfmt.toml must exist at the repository root: rustfmt would read configs outside the key')
    configs = ('Cargo.toml', 'rustfmt.toml', '.rustfmt.toml')
    files = list(walk('.', lambda name: name.endswith('.rs') or name in configs))
    # `rustfmt --version` names no build, so the rustc build (its commit and
    # LLVM) and the bytes of the rustfmt cargo fmt runs (RUSTFMT, else PATH) do.
    binary = shutil.which(os.environ.get('RUSTFMT', 'rustfmt'))
    if binary is None:
        raise SystemExit('rustfmt is not on PATH; run through sh scripts/engine-env.sh')
    rustfmt = hashlib.sha256(Path(binary).resolve().read_bytes()).hexdigest()
    return [tool('rustfmt', '--version'), tool('rustc', '-vV'), rustfmt], files + [ROOT / 'rust-toolchain.toml']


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


def parser_typecheck():
    # The parser's tests run under Node type stripping, which never type-checks.
    # Uncached, a fresh program emits its declarations (their diagnostics are
    # part of the check) into a scratch directory and keeps no build info.
    tsc = ['node', 'node_modules/typescript/bin/tsc', '-p', 'packages/oracle-parser']
    if not no_cache():
        return subprocess.run(tsc, cwd=ROOT).returncode
    with tempfile.TemporaryDirectory(prefix='parser-typecheck-') as scratch:
        return subprocess.run([*tsc, '--incremental', 'false', '--outDir', scratch], cwd=ROOT).returncode


# A guard without inputs keeps its own record (tsc's build info).
GUARDS = {'format': (format_inputs, format_check), 'generated-ast': (generated_ast_inputs, generated_ast_check),
          'parser-typecheck': (None, parser_typecheck)}


def main(name, cache=CACHE):
    inputs, check = GUARDS[name]
    if inputs is None or no_cache():
        return check()
    expected = key(*inputs())
    record = cache / f'{name}.json'
    try:
        if json.loads(record.read_text())['key'] == expected:
            print(f'{name}: unchanged inputs {expected[:16]} passed before; reused')
            return 0
    except (OSError, ValueError, KeyError):
        pass
    code = check()
    if code == 0 and key(*inputs()) != expected:
        print(f'{name}: inputs changed during the check; pass not recorded', file=sys.stderr)
    elif code == 0:
        cache.mkdir(parents=True, exist_ok=True)
        temporary = record.with_suffix(f'.{os.getpid()}.tmp')
        temporary.write_text(json.dumps({'key': expected}) + '\n')
        temporary.replace(record)
    return code


if __name__ == '__main__':
    if len(sys.argv) != 2 or sys.argv[1] not in GUARDS:
        sys.exit(f'usage: check-cached.py {"|".join(GUARDS)}')
    sys.exit(main(sys.argv[1]))
