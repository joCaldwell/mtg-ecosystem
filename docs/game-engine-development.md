# Engine development

Kind: Agent rules.

How agents enter, verify, publish and clean up engine, parser and server work
(package manuals own package commands; [architecture](game-engine-architecture.md)
owns invariants and code map).

## Enter a task

Inspect status, branch, HEAD, base and existing edits. Independent work bases on
current `origin/main`; dependent work uses its assigned base. Use a bound T3
checkout; coordinate owned files and one native-work owner.

```sh
git status --short --branch
git config --local commit.gpgsign false
sh scripts/engine-env.sh node scripts/engine-doctor.ts --json
sh scripts/engine-env.sh node scripts/check-engine.ts --plan
```

Ask Josh only for unresolved product intent, unauthorized destructive actions or
inaccessible credentials. Failed checks never authorize changing expected rules
outcomes.

## Fresh worktree

Reuse healthy dependencies; bootstrap only when missing/broken and unowned:

```sh
sh scripts/engine-bootstrap.sh
sh scripts/engine-env.sh npm run check:engine:tooling
```

Bootstrap runs locked root/engine/parser `npm ci --ignore-scripts`, then doctor
(exits `0` healthy/warnings, `1` unhealthy, `2` bad args; check stderr). It
installs no native tools and touches no refs.

[.node-version](../.node-version) and [rust-toolchain.toml](../rust-toolchain.toml)
pin Node and Rust. `sh scripts/engine-env.sh COMMAND` selects the pinned bundle
under `~/.local/share/mtg-ecosystem/engine-toolchains/` (override with absolute
`MTG_ENGINE_TOOLCHAIN_ROOT`), pins `CARGO_TARGET_DIR` to the checkout's
`target/engine` unless overridden, and installs nothing. Native hosting requires
Linux.

## Choose focused checks

Build first: run the cheapest compile check covering the diff and one affected
witness when useful. Docs-only PRs need `npm run check:docs` and `git diff --check`.
Defer broad regressions, property matrices, end-to-end qualification and extra
reviews unless requested or diagnosing a failure. Confirm selectors executed;
skipped/unrun checks are omissions.

**Two-tier recovery (Josh, 2026-12-02).** Per PR, `assert_recoverable` replays
to the boundary in `Off`, recovers once in `Detailed` at quantum `1`, and
restores/forks it; `assert_recoverable_pending` checks only the first pending
decision once per test; `restore_snapshot` verifies successive snapshots
incrementally (`SnapshotVerifier` per trace mode). On demand, `MTG_RECOVERY=full`
runs every trace mode and both quanta at every checkpoint, restores standalone
and runs full trimmed step counts (`full_recovery()`); `check:engine:slow` runs
it with slow-tier simulator games. No nightly run exists—run the slow tier when
changing core recovery/snapshot/trace code or `mtg-sim`'s `play`, `pods`,
`analytics`, `paired`, `search_jobs` or `pod_cli`.

Pick witnesses for the changed boundary: exact frozen source for rules/compiler
(synthetic AST/KIR until real cards lower), affected harness tests for tooling,
and targeted tests for shape/isolation/atomic-rejection/recovery contracts.
Prefer shared invariant tests over per-card matrices.

Live attempts need a done criterion and deadline upfront; timeout means
inconclusive (keep records; no blind restarts or polling). Reuse receipts only
when source, tests, fixtures, deps and config match. Docs, review, commit/push
and unrelated merges need no native reruns. Review immutable commits against
base-branch rules, focused on the diff and open findings.

After three failed repair rounds on one failure, keep repro/attempts, stop the
loop and escalate to Josh while continuing independent work. Never retry until
green, add sleeps, hide flakes or weaken rules/privacy/recovery assertions.
Remove tests only with a retained replacement or documented obsolete contract.
Add permanent rules only for demonstrated misses (with trigger and check); prune
obsolete rules.

### Inner loop and one gate

Iterate on the selector touched, run cheap checks (`check:engine` or focused
`cargo check`, plus `check:docs`), then run the gate once on the published commit:

```sh
npm run engine:dev -- test -p mtg-compiler --lib FILTER
npm run engine:dev -- test -p mtg-core --test rules FILTER
sh scripts/engine-env.sh npm run check:engine:gate
```

| Command | Executes |
| --- | --- |
| `npm run check:engine` | Live guards, formatting, workspace `cargo check` (`mtg-core/testkit`), production `mtg-server`/`mtg-sim` check |
| `npm run check:engine:gate` | Overlapped gate ([check-engine-fast-gate.ts](../scripts/check-engine-fast-gate.ts)): `cargo test --no-run` beside guards/format/parser/harness tests, then test binaries beside Clippy `-D warnings`, production check, doctests and `review-diff` |
| `npm run check:engine:review-diff` | [review_diff.py](../scripts/review_diff.py): fails guardrail rows above merge base; lists added/removed KIR variants and SDK names |
| `npm run check:engine:slow` | Live guards, `#[ignore = "slow tier"]` sim games and workspace tests under `MTG_RECOVERY=full` (on demand, never per PR) |
| `npm run check:engine:tooling` | Harness self-tests and live guards (no Cargo) |

Prefix with `sh scripts/engine-env.sh`; `--plan` prints commands and omissions.
Debug builds share `--workspace --features mtg-core/testkit` (`debug = 0`,
`lto = "off"`). Test threads use libtest's 2 MiB stack (matching production;
inherited `RUST_MIN_STACK` is stripped). Gate stamps/caches are keyed in
`scripts/check-engine-fast-gate.ts` and `scripts/check-cached.py`
(`MTG_ENGINE_GATE_NO_CACHE=1` forces fresh; `MTG_ENGINE_GATE_LEGACY=1` runs
sequentially). Whole-archive `engine:decks coverage --all` is diagnostic only.
Python suites require explicit filenames.

### Engine test topology

The gate requires passing tests from each harness in `scripts/check-engine-driver.ts`:

| Target | Scope |
| --- | --- |
| `mtg-core --test rules` | Turns, stack, combat, payment, commander, triggers, kernel, public adversarial inputs |
| `mtg-core --test recovery` | Snapshots, history, query work, search privacy, trace and budget invariance |
| `mtg-witness --test cards` | Runtime witnesses compiled from exact frozen source |
| `mtg-server --test host` | Host protocol, store, authorization and recovery |

`mtg-core/testkit` provides `FixtureCatalog`, `Board` and `Driver`; public
adversarial modules use only the public API. Recovery endpoints share
`assert_recoverable`. Test helpers must not spawn thread pools.

## Cargo coordination

Each worktree builds in its own `target/engine` under an advisory lock.
`check:engine*`, `engine:dev` (accepting Cargo `check`/`build`/`test`/`clippy`)
and `play-deck.sh` acquire that lock internally—never acquire it twice. Builds
share one machine-wide jobserver ([engine-jobserver.py](../scripts/engine-jobserver.py);
do not pin `CARGO_BUILD_JOBS`), and full gates share two machine-wide gate slots.

## Bound and publish a PR

Deliver one coherent change ([work rules](game-engine-rework.md#work-rules)),
staging owned files only. On blocked publication, preserve failures, patches and
bases. Hand off diff summary, checks run/omitted with results and open work;
pass this policy to every delegate brief.

## Measurement and deck work

`npm run engine:decks -- COMMAND` drives deck work on a release `mtg-sim`
(`scripts/engine-decks.py` owns flags/reports):

```sh
npm run engine:decks -- coverage SIM --out NEW_DIR [--baseline OLD/report.json] [--all]
npm run engine:decks -- stage SIM OUT --deck "Jo's Cascade"   # or --decklist FILE
npm run engine:decks -- play "Jo's Cascade" 0
npm run engine:decks -- bench SIM --bulk-artifact DIR --manifest-sha SHA --pod-decks A.json --swap SLOT:REMOVE:ADD --blocks 8 --out NEW_DIR
```

`--decklist FILE` schema: JSON object with string `name` and `cards` array of
`{oracle_id: string, quantity: int, is_commander: bool, name?: string | null}`
(at least one `is_commander: true`; unknown card keys reject; extra top-level
metadata allowed).

`coverage` is diagnostic ([measurement](game-engine-rework.md#measurement));
`stage` admits four copies via the R7 headless pod; `play` plays/replays from
HEAD; `bench` runs `mtg-sim bench-pair` (`sim/src/paired/`). Reuse the shared
`origin/main` baseline via `sh scripts/engine-env.sh python3 -B scripts/rework-baseline.py ensure`
(never rebuild per lane), and build the candidate once at the gated head with
`rework-baseline.py build OUT`. Compare timings only across matching source,
workload and cache state.

`python3 -B scripts/blocker-probe.py run --base origin/main` runs the test-only
`blocker_probe` (`compose/probe.rs`, no-op in product builds) past first failures
on every legal card, writing `blockers.jsonl`, `summary.md` and `compare.md` into
`--out` (caching base runs via `--cache` in the shared sweep-baseline target).
Concepts live in [blocker-concepts.tsv](../scripts/blocker-concepts.tsv) (planner-only
edits; unmatched codes count as `unlabelled` in `compare.md`, and counts are
upper bounds because each sentence stops at its first lowering failure).

`mtg_env.VecEnv` runs batched four-seat permitted-knowledge games
([`mtg_env.pyi`](../packages/game-engine/crates/env/python/mtg_env.pyi) owns its
contract). Build: `PYO3_PYTHON=/usr/bin/python3 sh scripts/engine-env.sh cargo build --locked -p mtg-env`.

## Storage and cleanup

Root [shared constraints](../AGENTS.md#shared-constraints) own `generated/` and
[input lock](../inputs.lock.json) rules. Remove detached play-deck checkouts
(`scripts/play-deck.sh`) with `git worktree remove --force`.

[scripts/inputs.py](../scripts/inputs.py) stores immutable bytes at
`~/.local/share/mtg-ecosystem/inputs/sha256/<hex>` (override `MTG_INPUT_STORE`)
via `import`, `verify`, `path` and `materialize` without overwriting conflicts;
treat hard-linked files as immutable. Scryfall's download cache refreshes
separately from these pins.

Pool B scripts, curated lists and ROCm lock (`requirements.lock.txt`, CPython
3.14.10 venv) live under `packages/game-engine/rl/`. Rebuild Pool B from locked
precons and current archive coverage TSVs (`RECORDS`, `BLOCKERS`):

```sh
cache=$(python3 scripts/inputs.py materialize mtgjson)
archive=$(python3 scripts/inputs.py path "$CURRENT_ARCHIVE_NAME")
python3 packages/game-engine/rl/poolb.py "$cache/mtgjson" RECORDS BLOCKERS OUT "$archive"
```

All Cargo routes build in `target/engine` ([.cargo/config.toml](../.cargo/config.toml)).
[engine-cache.py](../scripts/engine-cache.py) bounds it via `ENGINE_CACHE_MAX_GIB`
(default 8), prunes after Cargo, reaps idle incremental state, and seeds new
targets from `~/.cache/mtg-ecosystem/engine-seed/` (`ENGINE_CACHE_SEED=0`
disables); eviction acts only inside the locked target, and deleting the seed
costs only a rebuild. `engine-storage.py inventory` reports usage without
following symlinks. Stop an inactive worktree's owner before removing it (keep
its branch); preserve the input store, toolchains, unique evidence and user data.
