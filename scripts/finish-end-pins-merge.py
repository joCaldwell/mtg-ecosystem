#!/usr/bin/env python3
"""One-time helper for open branches merging `main` after END-PINS lands.

Usage (from the branch worktree root):
  git merge --no-commit origin/main || true
  python3 -B scripts/finish-end-pins-merge.py

- Drops every removed pin, catalog, shape, and generated-AST path (whether
  unmerged DU/UD or left tracked on the branch), without shell globs or `|| true`.
- Restores `origin/main`'s `oracle-ast-*.jsonl` entry in `inputs.lock.json`
  (preserving any unrelated lockfile additions) even when `inputs.lock.json`
  merged cleanly or conflicted.
- Reports any remaining real code conflicts (exiting 1 so you resolve them),
  or runs `scripts/refresh-card-fixtures.ts` when no code conflicts remain.
"""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

DELETED_EXACT = {
    'packages/game-engine/tests/fixtures/expected-ir.json',
    'packages/game-engine/tests/fixtures/expected-action-ir.json',
    'packages/game-engine/tests/fixtures/expected-composition-ir.json',
    'packages/game-engine/tests/fixtures/expected-match-ir.json',
    'packages/game-engine/tests/fixtures/expected-witness-ir.json',
    'packages/game-engine/tests/fixtures/catalogs/base.sha256',
    'packages/game-engine/tests/fixtures/catalogs/action.sha256',
    'packages/game-engine/tests/fixtures/catalogs/composition.sha256',
    'packages/game-engine/tests/fixtures/catalogs/match.sha256',
    'packages/game-engine/tests/fixtures/catalogs/witness.sha256',
    'packages/game-engine/tests/fixtures/accepted-archives.json',
    'packages/game-engine/tests/fixtures/witness-only/accepted-archives.json',
    'packages/game-engine/tests/fixtures/provenance.json',
    'packages/game-engine/tests/fixtures/witness-only/provenance.json',
    'packages/game-engine/tests/fixtures/proved-account-digests.json',
    'packages/game-engine/tests/fixtures/saves/chainwhirler-damage-2542999ec.json',
    'packages/game-engine/crates/oracle-ast/src/generated.rs',
    'packages/game-engine/crates/oracle-ast/src/steps.rs',
    'packages/game-engine/crates/oracle-ast/src/printed.rs',
    'packages/game-engine/crates/oracle-ast/src/field_inventory.rs',
    'packages/game-engine/crates/oracle-ast/src/vocab.rs',
    'packages/game-engine/crates/core/formats/capture.shape',
    'packages/game-engine/crates/core/formats/snapshot.shape',
    'packages/game-engine/crates/core/formats/work.shape',
    'packages/game-engine/crates/compiler/src/compile.rs',
    'packages/game-engine/crates/compiler/src/compile/tests.rs',
    'scripts/generate-rust-ast.legacy-decoder.sha256',
}


def is_deleted_pin(path: str) -> bool:
    if path in DELETED_EXACT:
        return True
    if path.startswith('packages/game-engine/tests/fixtures/'):
        name = Path(path).name
        if name.startswith('archive-manifest-r7-') and name.endswith('.json'):
            return True
        if name.startswith('compile-inputs-') and name.endswith('.json'):
            return True
    return False


def git(*args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    return subprocess.run(['git', *args], cwd=ROOT, capture_output=True, text=True, check=check)


def is_archive_key(key: str) -> bool:
    return key.startswith('oracle-ast-') and key.endswith('.jsonl')


def restore_lock_archive(main_ref: str) -> bool:
    """Keep main's oracle-ast-*.jsonl entry in inputs.lock.json while preserving other entries."""
    main_lock = json.loads(git('show', f'{main_ref}:inputs.lock.json').stdout)
    main_archives = [(k, v) for k, v in main_lock['inputs'].items() if is_archive_key(k)]
    if len(main_archives) != 1:
        raise SystemExit(f'{main_ref}:inputs.lock.json must have exactly one oracle-ast-*.jsonl entry')
    main_key, main_val = main_archives[0]

    unmerged = set(git('diff', '--name-only', '--diff-filter=U').stdout.splitlines())
    if 'inputs.lock.json' in unmerged:
        git('checkout', main_ref, '--', 'inputs.lock.json')
        git('add', 'inputs.lock.json')
        return True

    current_path = ROOT / 'inputs.lock.json'
    current_lock = json.loads(current_path.read_text(encoding='utf-8'))
    cur_archives = [(k, v) for k, v in current_lock['inputs'].items() if is_archive_key(k)]
    if cur_archives == [(main_key, main_val)]:
        return False

    new_inputs: dict[str, object] = {}
    inserted = False
    for k, v in current_lock['inputs'].items():
        if is_archive_key(k):
            if not inserted:
                new_inputs[main_key] = main_val
                inserted = True
        else:
            new_inputs[k] = v
    if not inserted:
        new_inputs[main_key] = main_val
    current_lock['inputs'] = new_inputs
    current_path.write_text(json.dumps(current_lock, indent=2) + '\n', encoding='utf-8')
    git('add', 'inputs.lock.json')
    return True


def main() -> int:
    main_ref = sys.argv[1] if len(sys.argv) > 1 else 'MERGE_HEAD'
    if git('rev-parse', '--verify', '--quiet', main_ref, check=False).returncode != 0:
        main_ref = 'origin/main'

    # Collect every tracked or unmerged path matching a deleted pin.
    tracked = set(git('ls-files').stdout.splitlines())
    unmerged = set(git('diff', '--name-only', '--diff-filter=U').stdout.splitlines())
    to_remove = sorted(p for p in (tracked | unmerged) if is_deleted_pin(p))
    if to_remove:
        git('rm', '-f', '--', *to_remove)
        print(f'removed {len(to_remove)} deleted pin/generated file(s)')

    if restore_lock_archive(main_ref):
        print(f'restored oracle-ast archive pin in inputs.lock.json from {main_ref}')

    remaining = sorted(p for p in git('diff', '--name-only', '--diff-filter=U').stdout.splitlines() if p)
    if remaining:
        print('remaining code conflicts to resolve by hand:')
        for path in remaining:
            print(f'  {path}')
        print('after resolving and committing, run: sh scripts/engine-env.sh node scripts/refresh-card-fixtures.ts')
        return 1

    print('no remaining conflicts; refreshing stale fixture cards...')
    res = subprocess.run(
        ['sh', 'scripts/engine-env.sh', 'node', 'scripts/refresh-card-fixtures.ts'],
        cwd=ROOT, check=False,
    )
    return res.returncode


if __name__ == '__main__':
    raise SystemExit(main())
