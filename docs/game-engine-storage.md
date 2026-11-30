# Engine storage, caches and historical evidence

## What is protected (Josh, 2026-11-30)

After a PR merges, only these are protected:

| Class | Examples |
| --- | --- |
| Frozen card data | `.scryfall-cache` source pins: Oracle and paper snapshots, the pinned Comprehensive Rules text |
| Pinned archives still in use | The registered R7 cut and its frozen compile inputs; byte-pinned R5 (`generated/oracle-ast-phase1-r5.jsonl`, never regenerated) and the R6 files that `catalog verify`/`extract`, witnesses or profiles still read |
| Toolchains | External `~/.local/share/mtg-ecosystem/engine-toolchains/` |

Everything else under `generated/` (sweep receipts, probe outputs, deck-play
runs, baselines, candidate archives no longer registered) and finished worktrees
are disposable. Tracked files, backend `data/` and other users' data are never
cleanup material. **Safety rule:** before deleting a path, check that no running
process (`lsof`, `/proc/*/cwd`) and no open PR or active lane still uses it.
Fresh downloads cannot replace pinned bytes, so never delete a protected file to
"refresh" it.

Git tracks qualified TypeScript SDK outputs for Railway builds under
`packages/game-server/sdk/dist/` and `packages/game-server/sdk/generated/`, plus
`packages/game/generated/sdk-identity.ts`. The structure guard rejects `target`,
`node_modules`, `.scryfall-cache` and `__pycache__` paths, and ELF, Wasm and SQLite
payloads, within these outputs.

## Cache selection and lifecycle

After pinned tool selection, `python3 scripts/engine-cache.py path` prints an
absolute CARGO_TARGET_DIR without writes. Explicit overrides win; otherwise each
worktree uses its own ignored `<worktree>/target/engine`, so removing a checkout
reclaims its cache. `lock` prints that target's advisory lock,
`~/.local/share/mtg-ecosystem/engine-verification/locks/cargo-<hash>.lock` (hash of
the canonical target; `MTG_ENGINE_LOCK_DIR` overrides the directory).

`status` reports allocated bytes, free space, selection, lock and budgets; `list`
reports every registered worktree's target size and lock state (`absent`, `idle`,
`busy`) plus legacy shared caches. `check` admits native work. Above **16 GiB
allocated** (`ENGINE_CACHE_MAX_GIB`) it evicts inside the target, under its lock,
until it fits: every `incremental/` directory, then profiles other than the gate's
`debug/`, then the whole target except `CACHEDIR.TAG`. A runner already holding the
lock passes its descriptor in `MTG_ENGINE_LOCK_FD`, which `check` verifies holds
the exclusive lock (never re-locking it); otherwise `check` takes the lock without
waiting. Eviction pins the checkout's own `target/engine` without following links,
requires a regular Cargo `CACHEDIR.TAG` and refuses a lock inside the target. An
explicit `CARGO_TARGET_DIR` elsewhere and `generated/` are never touched. Below
**16 GiB free** (`ENGINE_CACHE_MIN_FREE_GIB`) it fails without deleting. Nothing
may reference a file inside a target; copy a binary a receipt needs into
`generated/`. `generated/sweep-baselines/` is owned by `rework-baseline.py`:
reproducible per-commit sweep baselines (it keeps the six most recently used) and
their shared Cargo target `.target/`.

Cargo [local-source freshness](https://doc.rust-lang.org/stable/nightly-rustc/cargo/compiler/fingerprint/index.html)
uses mtimes, so a target explicitly shared across worktree baselines can reuse
stale local crates; prefer per-worktree targets. `list` also reports the unselected legacy
`$XDG_CACHE_HOME/mtg-ecosystem/cargo/<repo>/<rustc>` cache and global
`engine-verification/cargo.lock`; both are reclaimable when no build uses them.

## Abandoned bundle stages

A [frozen-input compile](game-engine-catalogs.md#frozen-input-compile) leaves a
private sibling stage if it fails, is interrupted after creating the stage, or
finds an identical published bundle; each retry creates a new stage.

```sh
mtg-sim catalog stages /path/to/destination-parent
mtg-sim catalog stages --remove /path/to/destination-parent/.bulk-stage-EXACT-NAME
```

Listing defaults to the current directory and recognizes only generated
`.bulk-stage-` names. Remove only a stage whose publisher has exited. Removal opens the
directory without following a leaf symlink, rechecks its identity before each
unlink and allows only regular files named `catalog.json`, `index.json`,
`manifest.json`, `outcomes.jsonl` and `compile-manifest.json`; it accepts empty and
partial stages. Directories, symlinks and other entries inside the named stage
block removal. The final directory removal is by name, so a concurrent swap can remove
only an empty replacement directory and leaves any replacement files intact; the
[frozen-input compile](game-engine-catalogs.md#frozen-input-compile) states the
POSIX limitation.

## Inventory and worktree cleanup

`python3 scripts/engine-storage.py inventory` visits Git-registered worktrees and
standard external stores, reports symlinks without following them and reads no
arbitrary home/secret files. Rows deduplicate hard links internally, but summing
rows can double count inodes.

A finished worktree whose PR has merged is disposable: stop its owner, apply the
safety rule, then `git worktree remove --force PATH` (this also deletes its
`target/`). Keep the branch as a recovery reference. `scripts/play-deck.sh` runs
(`generated/deck-play.*`) hold a detached `source/` checkout; remove it the same
way once no process uses the run.

`python3 scripts/engine-worktrees.py --worktree PATH [--apply --inactive --expect-head SHA]`
remains available as a cautious helper: it holds the worktree's Cargo lock,
checks ancestry in the integration base and active process references, and calls
`git worktree remove` without force. Until its follow-up lands it still refuses
trees holding ignored `node_modules`, `target` or `generated` files; that refusal
is no longer policy, so use the manual removal above for such trees.

## Historical evidence

Historical counts, acceptance and timings bind their own source revisions; they
never transfer to HEAD, never become mandatory checks for every edit and grant no
later consumer, release, performance or admission acceptance. A claim binds the
measured source, executable, toolchain and settings, catalog/profile digests,
commands and exits, executed selectors and omissions; a Git SHA alone cannot
identify dirty measured bytes. Corrected readers may authenticate completed
prefixes but cannot relabel failures or transfer acceptance.

The ledgers are in Git history:

- **Combined client native producer (observation 21).** Checkpoint
  `2305e2f81d433c86717eb1f35fa0fe7e5c6b22d4` (snapshot 26, observation 21,
  IR 1), engine build `5d922d685619c979173c56e50285b2eea79b506cb24d718195339b2126b47b4d`,
  server build `c1be893414c34a3869f059a872b053d4c69e77da21e98242ffb654a980372d15`;
  its `qualification.json` was retained at
  `~/.local/share/mtg-ecosystem/engine-evidence/native-game-client-observation21-combined-20261115/`.
- **Focused mechanic qualifications**: the [frozen ledger](https://github.com/joCaldwell/mtg-ecosystem/blob/c9f57aa09329d7dcc6bdd256b3f22639f67952da/docs/game-engine-evidence.md#later-focused-engine-qualification)
  and its [later revision](https://github.com/joCaldwell/mtg-ecosystem/blob/13704bf5781362a4fcf51848dc8a2f3e398fd87b/docs/game-engine-evidence.md#later-focused-engine-qualification).
- **Search, hosting and performance**: Foundations P7 (workload
  `commander-open-search-v1`, p95 2,719,864 µs over sixty quiet jobs) and P8
  hosting proofs in the [measurement ledger](https://github.com/joCaldwell/mtg-ecosystem/blob/2173ae3814fb8777e24e376b4ebf48fc7dccc7ea/docs/game-engine-evidence.md#search-hosting-and-performance)
  and [original P8 evidence](https://github.com/joCaldwell/mtg-ecosystem/blob/1c3eca4c37b90de02decca316fefab5c8035140e/docs/game-engine-server.md#verification-status-and-retained-failures).
- **Ramos, the report index and the D2c/D lifetime freeze**: the
  [Ramos record](https://github.com/joCaldwell/mtg-ecosystem/blob/13704bf5781362a4fcf51848dc8a2f3e398fd87b/docs/game-engine-evidence.md#ramos-land-and-library-choice-integration),
  [report index](https://github.com/joCaldwell/mtg-ecosystem/blob/c9f57aa09329d7dcc6bdd256b3f22639f67952da/docs/game-engine-evidence.md#historical-provenance-lookup)
  (resolve another report with `git show 1c3eca4c37b90de02decca316fefab5c8035140e:docs/NAME.md`)
  and [lifetime record](https://github.com/joCaldwell/mtg-ecosystem/blob/33dcbe9df5c0cc7fef5f8d67f97adb85a3af4cdb/docs/game-engine-evidence.md#accepted-d2c-d-and-lifetime-freeze).
- **Rework analysis**: the 2026-11-27 plan and Sweep 5 measurements in the
  [foundation plan's history](game-engine-rework.md#history).

Bundles in the external `~/.local/share/mtg-ecosystem/engine-evidence/` store
are not protected; nothing at HEAD rebuilds or re-verifies them, and the Git
records above stay authoritative after they are deleted.
