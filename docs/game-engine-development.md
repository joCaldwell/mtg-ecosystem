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
existing absolute `MTG_ENGINE_TOOLCHAIN_ROOT`), sets process-local paths and
installs nothing. Native hosting requires Linux.

## Choose focused checks

Build first. Run the cheapest compile check that covers the diff and one directly
affected witness when useful. Docs-only changes need `npm run check:docs` and
`git diff --check`. Defer broad regressions, property matrices, end-to-end
qualification and extra reviews unless requested or needed to diagnose a
failure. Confirm the selector executed; skipped and unrun checks are omissions.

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
| `npm run check:engine:gate` | The above with Clippy `-D warnings`, parser archive agreement, every workspace unit, doc and integration test, and all harness self-tests |
| `npm run check:engine:tooling` | Harness self-tests and live guards; no Cargo |

Prefix with `sh scripts/engine-env.sh`; `--plan` prints commands and omissions.
Debug commands share one feature shape (`--workspace --features
mtg-core/testkit`) and keep assertions and overflow checks. Whole-archive
`engine:decks coverage --all` is an optional diagnostic, never a required check.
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
npm run engine:decks -- coverage SIM --out generated/NEW [--baseline OLD/report.json] [--all]
npm run engine:decks -- stage SIM OUT --deck "Jo's Cascade"   # or --decklist FILE
npm run engine:decks -- play "Jo's Cascade" 0
npm run engine:decks -- bench SIM --bulk-artifact DIR --manifest-sha SHA --pod-decks A.json --swap SLOT:REMOVE:ADD --blocks 8 --out generated/NEW
```

`coverage` is a diagnostic; it does not choose work. The capability lead owns the
blocker/concept taxonomy and the all-blocker probe on merged main
([measurement](game-engine-rework.md#measurement)); lanes report before/after
numbers without reclassifying in the same PR. `stage` admits four copies of a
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
builds. It writes `generated/blocker-probe/{blockers.jsonl,summary.md,compare.md}`;
paste `compare.md` into the PR body. Base runs are caches under
`generated/blocker-probe-cache/`, built in the shared sweep-baseline target.
Concepts come from [blocker-concepts.tsv](../scripts/blocker-concepts.tsv), which
only the lead and probe owner edit. Codes no row matches count as `unlabelled`,
and `compare.md` reports unlabelled instances added, so a renamed code shows as
removed and unlabelled rather than as progress. Unblock counts are upper bounds:
the probe sees only the first lowering failure within a sentence.

`mtg_env.VecEnv` runs batched four-seat games for training, exposing only the
acting seat's permitted knowledge; the typed stub
[`mtg_env.pyi`](../packages/game-engine/crates/env/python/mtg_env.pyi) owns its
contract. Build with `PYO3_PYTHON=/usr/bin/python3 sh scripts/engine-env.sh cargo
build --locked -p mtg-env`.

## Storage and cleanup

After a PR merges, only these are protected:

| Class | Examples |
| --- | --- |
| Frozen card data | `.scryfall-cache` source pins: Oracle and paper snapshots, the pinned Comprehensive Rules |
| Pinned archives in use | The registered R7 cut and its compile inputs; byte-pinned R5 (`generated/oracle-ast-phase1-r5.jsonl`, never regenerated) and the R6 files that `catalog verify`/`extract`, witnesses or profiles still read |
| Toolchains | `~/.local/share/mtg-ecosystem/engine-toolchains/` |

Everything else under `generated/` and finished worktrees are disposable.
Tracked files, backend `data/` and other users' data are never cleanup material.
**Before deleting a path, check that no running process (`lsof`, `/proc/*/cwd`)
and no open PR or active lane still uses it.** Fresh downloads cannot replace
pinned bytes, so never delete a protected file to refresh it. Git tracks the
qualified SDK outputs under `packages/game-server/sdk/{dist,generated}/` and
`packages/game/generated/sdk-identity.ts`; the structure guard rejects build and
binary payloads there.

`python3 scripts/engine-cache.py status|list|check` reports and admits the
per-worktree cache: above 16 GiB allocated it evicts inside the target under its
lock, below 16 GiB free it fails without deleting. Nothing may reference a file
inside a target; copy a binary a receipt needs into `generated/`.
`python3 scripts/engine-storage.py inventory` reports usage without following
symlinks.

Remove a finished worktree whose PR merged after stopping its owner and applying
the safety rule: `git worktree remove --force PATH` (this deletes its `target/`).
Keep the branch. `generated/deck-play.*` runs hold a detached `source/` checkout;
remove them the same way.

Historical counts, acceptance and timings bind their own source revisions and
never transfer to HEAD; they live in Git history.
