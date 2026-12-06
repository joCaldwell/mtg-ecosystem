# Engine development

Kind: Agent rules.

How agents enter, check, publish and clean up engine, parser and server work.
The verification policy applies to every package and delegate; package manuals
own their own commands. [Architecture](game-engine-architecture.md) owns
invariants and the code map.

## Enter a task

Inspect status, branch, HEAD, assigned base and existing changes. Independent work
uses current `origin/main`; dependent work uses its assigned base. In T3 use a
bound checkout. Coordinate owned files and one native-work owner.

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

Reuse healthy dependencies. Only when they are missing/broken and unowned, run:

```sh
sh scripts/engine-bootstrap.sh
sh scripts/engine-env.sh npm run check:engine:tooling
```

Bootstrap runs locked root/engine/parser `npm ci` without scripts, then doctor;
it installs no native tools and changes no refs. Applications and the SDK use
isolated installs. Doctor exits 0 healthy/warnings, 1 unhealthy, 2 invalid
arguments; inspect stderr too.

[.node-version](../.node-version) and [rust-toolchain.toml](../rust-toolchain.toml)
pin Node and Rust. `sh scripts/engine-env.sh COMMAND` selects the pinned bundle
under `~/.local/share/mtg-ecosystem/engine-toolchains/` (override with an
existing absolute `MTG_ENGINE_TOOLCHAIN_ROOT`), pins `CARGO_TARGET_DIR` to the
checkout's `target/engine` (unless explicitly overridden), sets process-local
paths and installs nothing. Native hosting requires Linux.

## Choose focused checks

Build first. Run the cheapest compile check that covers the diff and one directly
affected witness when useful. Docs-only changes need `npm run check:docs` and
`git diff --check`. Defer broad regressions, property matrices, end-to-end
qualification and extra reviews unless requested or needed to diagnose a
failure. Confirm the selector executed; skipped and unrun checks are omissions.

Recovery has two tiers (Josh, 2026-12-02). Per PR, `assert_recoverable` replays
to the boundary in Off, recovers the journal once in Detailed at quantum 1 and
restores (a Detailed replay) and forks it; `assert_recoverable_pending` proves
only the first pending decision, once per test. Per PR, `restore_snapshot`
verifies a test's successive snapshots incrementally with one `SnapshotVerifier`
per trace mode. On demand, `MTG_RECOVERY=full` runs every trace mode at both
quanta at every checkpoint, restores standalone and runs the full step counts of
trimmed recovery tests (`full_recovery()`); `check:engine:slow` runs it with
the slow-tier simulator games. There is no nightly run: run the slow tier when
changing core recovery, snapshot or trace code, or `mtg-sim`'s `play`, `pods`,
`analytics`, `paired`, `search_jobs` or `pod_cli` code.

Choose a witness for the changed boundary: exact frozen source for rules and
compiler changes (synthetic AST/KIR witnesses for groundwork until real cards
lower), affected harness tests for tooling, and a targeted shape, isolation,
atomic rejection or recovery test for those contracts. Prefer shared invariant
cases to per-card matrices.

Live attempts need a done criterion and deadline before starting. A bounded
witness qualifies only its exercised path. Timeout means inconclusive; retain
the record without blind restarts or polling unchanged state. Reuse receipts only
after comparing tested source, tests, fixtures, dependencies and configuration.
Docs, review, commit/push and unrelated merges alone need no native reruns.
Review immutable commits using base-branch instructions, focused on the diff and
unresolved findings.

After three unsuccessful repair rounds for the same failure, retain reproduction
and attempted fixes, stop that loop and escalate to Josh while continuing
independent work. Never retry until green, add sleeps, hide flakes or weaken
rules/privacy/recovery assertions. Remove tests only with a concrete retained
replacement or a documented obsolete contract. Add a permanent rule only for a
demonstrated miss, with its trigger and check; prune obsolete rules.

### Inner loop and one gate

While coding, run only the selector the edit touches. Before the gate, run the
cheap checks (`check:engine` or a focused `cargo check`, plus `check:docs` when
docs changed). Run the gate once, on the commit you publish:

```sh
npm run engine:dev -- test -p mtg-compiler --lib FILTER
npm run engine:dev -- test -p mtg-core --test rules FILTER
sh scripts/engine-env.sh npm run check:engine:gate
```

| Command | Executes |
| --- | --- |
| `npm run check:engine` | Live guards, formatting, workspace `cargo check` with `mtg-core/testkit`, production `mtg-server`/`mtg-sim` check |
| `npm run check:engine:gate` | Overlapped gate ([check-engine-fast-gate.ts](../scripts/check-engine-fast-gate.ts)): Stage 0 overlaps `cargo test --no-run` with live guards, formatting, stamped parser checks and harness self-tests; Stage 1 runs test binaries beside Clippy `-D warnings`, the production check, `cargo test --doc` and `review-diff` |
| `npm run check:engine:review-diff` | [review_diff.py](../scripts/review_diff.py) alone: fails guardrail rows above the merge base; lists added/removed KIR variants and SDK names |
| `npm run check:engine:slow` | Live guards, the `#[ignore = "slow tier"]` simulator games, and every workspace test under `MTG_RECOVERY=full`; on demand, never per PR |
| `npm run check:engine:tooling` | Harness self-tests and live guards; no Cargo |

Prefix with `sh scripts/engine-env.sh`; `--plan` prints commands and omissions.
Debug commands share one feature shape (`--workspace --features
mtg-core/testkit`) under `[profile.dev]` (`debug = 0`, `lto = "off"`), keeping
assertions, overflow checks and panic `file:line`. Test threads keep libtest's
default 2 MiB stack, as production threads do; the driver drops any inherited
`RUST_MIN_STACK`, so deeper stacks fail.
Stamps under `<CARGO_TARGET_DIR>/gate-stamps/` key each non-Cargo phase's
listed files, tool executables, installed npm packages, relevant environment and
worktree, and are written only after the end-of-run source identity matches the
start; set `MTG_ENGINE_GATE_NO_CACHE=1` to bypass them or
`MTG_ENGINE_GATE_LEGACY=1` for the sequential path. The archive agreement and
`scripts/check-cached.py` guards also reuse an earlier pass from the deletable
top-level cache (a key over every input byte and tool version, or tsc's build
info); the same switch runs them fresh, reading and writing no record.
Whole-archive `engine:decks coverage --all` is an optional diagnostic, never a
required check.
Python suites need explicit filenames.

### Engine test topology

The gate requires a passing test from each harness named in
`scripts/check-engine-driver.ts`. Integration suites:

| Target | Scope |
| --- | --- |
| `mtg-core --test rules` | Turns, stack, combat, payment, commander, triggers, kernel and public adversarial inputs |
| `mtg-core --test recovery` | Snapshots, history, query work, search privacy, trace and budget invariance |
| `mtg-witness --test cards` | Runtime witnesses compiled from exact frozen source |
| `mtg-server --test host` | Host protocol, store, authorization and recovery |

Core's `testkit` feature supplies `FixtureCatalog`, `Board` (private scenarios)
and `Driver`; public adversarial modules use only the public API. Recovery
endpoints share `assert_recoverable`. Test helpers must not spawn their own
thread pools.

## Cargo coordination

Each worktree builds in its own `target/engine` under that target's advisory
lock, so worktrees never invalidate each other. `check:engine*`, `engine:dev` and
`play-deck.sh` own the lock internally: never acquire it twice. `engine:dev`
accepts Cargo `check`, `build`, `test` or `clippy` arguments. Builds share one
machine-wide jobserver ([engine-jobserver.py](../scripts/engine-jobserver.py));
do not pin `CARGO_BUILD_JOBS` in lane briefs. Full gates run through two
machine-wide gate slots.

## Bound and publish a PR

Deliver one coherent change through shared systems and general primitives
([work rules](game-engine-rework.md#work-rules)), never card-name dispatch. Stage
owned files only and disable signing locally. If publication blocks, preserve
failures, patches and bases. Hand off a diff summary, the checks run and omitted
(with results) and open work; pass this policy to every delegate brief.

## Measurement and deck work

`npm run engine:decks -- COMMAND` is the one deck harness, on a release `mtg-sim`
built from this checkout; `scripts/engine-decks.py` owns options and reports:

```sh
npm run engine:decks -- coverage SIM --out NEW_DIR [--baseline OLD/report.json] [--all]
npm run engine:decks -- stage SIM OUT --deck "Jo's Cascade"   # or --decklist FILE
npm run engine:decks -- play "Jo's Cascade" 0
npm run engine:decks -- bench SIM --bulk-artifact DIR --manifest-sha SHA --pod-decks A.json --swap SLOT:REMOVE:ADD --blocks 8 --out NEW_DIR
```

`--decklist FILE` takes one JSON deck object with a string `name` and a
`cards` array. Each card has a string `oracle_id`, an integer `quantity`,
a boolean `is_commander` and an optional display `name` (string or null).
At least one card needs `"is_commander": true`. Unknown card keys are input
errors. Additional top-level target-deck metadata is accepted.

`coverage` is a diagnostic; it does not choose work. The planner owns the
blocker/concept taxonomy and the all-blocker probe on merged main
([measurement](game-engine-rework.md#measurement)); it is a diagnostic, not a
per-PR metric. `stage` admits four copies of a
deck through the R7 headless pod; `play` plays and replays it from HEAD; `bench`
runs `mtg-sim bench-pair`, whose statistics live in `sim/src/paired/`. Do not
rebuild a main baseline per lane: `sh scripts/engine-env.sh python3 -B
scripts/rework-baseline.py ensure` prints the shared `origin/main` baseline, and
`rework-baseline.py build OUT` builds this checkout's candidate once, at the head
that will be gated. Compare timings only across matching source, workload and
cache state.

`python3 -B scripts/blocker-probe.py run --base origin/main` runs that probe: it
follows every legal card past its first failure through the test-only
`blocker_probe` and the hooks in `compose/probe.rs`, which are no-ops in product
builds. It writes `blockers.jsonl`, `summary.md` and `compare.md` to its `--out`
directory in the cache. Use it to find example cards; never paste its numbers
into a PR body as evidence. Base runs are cached
by `--cache` and built in the shared sweep-baseline target.
Concepts come from [blocker-concepts.tsv](../scripts/blocker-concepts.tsv), which
only the planner edits. Codes no row matches count as `unlabelled`,
and `compare.md` reports unlabelled instances added, so a renamed code shows as
removed and unlabelled rather than as progress. Unblock counts are upper bounds:
the probe sees only the first lowering failure within a sentence.

`mtg_env.VecEnv` runs batched four-seat games for training, exposing only the
acting seat's permitted knowledge; the typed stub
[`mtg_env.pyi`](../packages/game-engine/crates/env/python/mtg_env.pyi) owns its
contract. Build with `PYO3_PYTHON=/usr/bin/python3 sh scripts/engine-env.sh cargo
build --locked -p mtg-env`.

## Storage and cleanup

Top-level `generated/` is a cache and may be deleted at any time. Every producer
rebuilds from tracked code and [locked inputs](../inputs.lock.json). Add a lock
entry for each new external download used by a producer. Never put the only copy
of anything in this cache. Cite the reproduction command in docs, briefs and
code. Keep handwritten scripts and curated data in Git and local handoffs in
`~/.local/share/mtg-ecosystem/agent-state/`. Deck-play runs in the cache
(`scripts/play-deck.sh`) are reproducible and hold a detached checkout with its
own target; remove them with `git worktree remove --force`. Git tracks the SDK
outputs under `packages/game-server/sdk/{dist,generated}/`; they are not cache.

The [resolver](../scripts/inputs.py) keeps immutable bytes at
`~/.local/share/mtg-ecosystem/inputs/sha256/<hex>` (`MTG_INPUT_STORE` overrides
the `inputs` directory). `import FILE [--name NAME]` admits exact bytes.
`import --from-checkout DIR` hard-links all pins from the legacy layout on the
same filesystem. `verify [NAME ...]` checks content hashes. `path NAME` returns
the stored file, and `materialize [NAME ...]` creates an equivalent named cache
view for readers that require archive basenames. The resolver never replaces a
conflicting file. Treat hard-linked files as immutable. The Scryfall download
cache may be refreshed separately from these pins.

Pool B code, curated lists and the captured ROCm requirements live under
`packages/game-engine/rl/`. Recreate the environment with CPython 3.14.10 `-m
venv` and install `requirements.lock.txt` from that environment. To build Pool B
from the locked precons and the current archive's legality snapshot, use that
archive's coverage TSVs as `RECORDS` and `BLOCKERS`.

```sh
cache=$(python3 scripts/inputs.py materialize mtgjson)
archive=$(python3 scripts/inputs.py path "$CURRENT_ARCHIVE_NAME")
python3 packages/game-engine/rl/poolb.py "$cache/mtgjson" RECORDS BLOCKERS OUT "$archive"
```

Every Cargo route, bare `cargo` included, builds in the worktree's
`target/engine` ([.cargo/config.toml](../.cargo/config.toml)), which
[engine-cache.py](../scripts/engine-cache.py) owns. `status|list|check` report
and bound it: over `ENGINE_CACHE_MAX_GIB` (8), `check` evicts profiles other than
the gate's `debug`, then incremental state, then the target. `engine:dev` and `check:engine*` run
`prune` after Cargo. The
regenerated `mtg-oracle-ast` crate keeps no incremental state, which little
reuses. Eviction, prune and idle eviction act only inside the selected target,
under its lock and Cargo's build locks; while a Cargo builds there, `check`
evicts nothing. A unit is one Cargo compilation: its fingerprint and outputs. Prune
deletes incremental sessions older than the newest finalized one, incremental
crates untouched for `ENGINE_CACHE_STALE_HOURS` (6), units unused for those hours
whose package target and output kinds have a more recently used build, and units
unused for `ENGINE_CACHE_UNUSED_DAYS` (7). A fingerprint's access time records
use; on a `noatime` mount no unit is pruned. Prune also starts one detached
reaper per target, which deletes `incremental/` once no rustc session has started
for `ENGINE_CACHE_IDLE_MINUTES` (1440, a day; 0 disables). `idle --now` evicts at once;
the next build recompiles edited crates without incremental state.

Prune publishes external dependency units to a shared seed at
`~/.cache/mtg-ecosystem/engine-seed/<key>/` (`ENGINE_CACHE_SEED_DIR` moves it to
a new or empty directory, never `/`, `HOME`, the repository or a symlinked path;
`ENGINE_CACHE_SEED=0` disables), keyed by `Cargo.lock`, the toolchain pin,
workspace manifests, Cargo config and rustflags, wrapper and profile variables;
`check` seeds a fresh target from it. `.rlib`, `.rmeta` and `.so` outputs are
hard links, which rustc and the linker replace by rename; fingerprints, dep-info
and build-script output are copies. The newest `ENGINE_CACHE_SEED_KEEP` (3) generations survive, retired only while
no worktree reads the seed;
`seed` reports them, and deleting the seed costs only a rebuild.
`engine-storage.py inventory` reports usage without following symlinks. Stop an
inactive worktree's owner before removing its checkout and keep its branch.
Preserve the input store, toolchains, unique evidence and user data.
