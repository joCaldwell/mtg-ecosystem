# Engine development

Kind: Agent rules.

## Enter a task

Inspect working tree status, branch, HEAD and base. Base independent work on `origin/main`; base dependent work on its assigned base.

```sh
git status --short --branch
git config --local commit.gpgsign false
sh scripts/engine-env.sh node scripts/engine-doctor.ts --json
sh scripts/engine-env.sh node scripts/check-engine.ts --plan
```

Ask Josh only for unresolved product intent, unauthorized destructive actions or inaccessible credentials. Failed checks never authorize changing expected rules outcomes.

## Toolchain setup

Bootstrap only when missing or broken; `MTG_ENGINE_TOOLCHAIN_ROOT` overrides the toolchain location. Native hosting is Linux-only.

```sh
sh scripts/engine-bootstrap.sh
sh scripts/engine-env.sh npm run check:engine:tooling
```

## Choose focused checks

- **Docs-only PRs:** run `npm run check:docs` and `git diff --check`; list unrun checks as omissions.
- **Slow tier:** run `npm run check:engine:slow` (uses `MTG_RECOVERY=full`; adds the production server/sim check and every harness self-test) when recovery, snapshot, sim-pod or harness code changes.
- **Live attempts:** set deadlines; escalate after three failed rounds; never retry until green.

### Inner loop and one gate

Iterate on the touched selector with `check:engine` or `engine:dev`, then run one gate at final HEAD (`MTG_ENGINE_GATE_NO_CACHE=1` bypasses guard caches; pass explicit Python filenames when running scripts). Repo commands are quiet by default (one summary on pass; capped errors plus a log path on failure); pass `--verbose` or `MTG_VERBOSE=1` for full output (`CI=1` prints full failures inline):

- `sh scripts/engine-env.sh npm run check:engine` — guards, format, workspace `cargo check`, production server/sim check.
- `sh scripts/engine-env.sh npm run check:engine:gate` — overlapped gate. Guards and format always run; tests, Clippy `-D warnings`, doctests and `review-diff` run only when the diff from the `origin/main` merge base touches a Rust input (`RUST_AREA` in `scripts/check-engine-fast-gate.ts`), and parser, client-typecheck (SDK schema, scripts or sources: SDK build, client fixtures, `packages/game` typecheck) and self-test phases only when their area changed. No merge base runs everything.
- `sh scripts/engine-env.sh npm run check:engine:review-diff` — fails guardrail rows above merge base; lists KIR/SDK name diffs.
- `sh scripts/engine-env.sh python3 -B scripts/review_diff.py --identical` — refactor zero-diff gate: fails on any compiler output, seeded pod digest or wire change from merge base.
- `sh scripts/engine-env.sh npm run check:engine:tooling` — harness tests and guards without Cargo.

## Client scenario frames

An engine lane fills the shared binary cache after a merge. A client lane on the same machine fetches without Rust. Both commands default to `origin/main`. Use the same base revision for both.

```sh
npm run engine:bin-fill -- --commit REV
npm run engine:frames -- --commit REV --scenario scenario.json --out /tmp/port-town
```

Use a new output directory. For Port Town, save this witness input as `scenario.json`.

```json
{"cards":["458d2b12-f578-4392-98d3-c3bc83f316c4"],"board":"any; 0H Port Town; 0H Island; 0H Forest","seats":[0,1],"steps":[{"name":"offer","script":"land 0"},{"name":"reveal","script":"pickc 1"}]}
```

Use fixture UUIDs and the board and command syntax in `packages/game-engine/crates/witness/src/scenario.rs`. Each named step advances to the next decision or game end. `frames.json` lists the step name, seat, permitted observation and event delta for each requested seat. Omit `--scenario` for binaries alone. On a miss, send the printed fill command to the engine lane.

## Cargo coordination

- Never spawn thread pools inside test helpers.
- Never acquire the `target/engine` lock twice in one process tree.
- Never pin `CARGO_BUILD_JOBS`.

## Measurement and deck work

```sh
npm run engine:decks -- coverage SIM --out NEW_DIR [--baseline OLD/report.json] [--all]
npm run engine:decks -- stage SIM OUT --deck "Jo's Cascade"   # or --decklist FILE
npm run engine:decks -- play "Jo's Cascade" 0
npm run engine:decks -- bench SIM --bulk-artifact DIR --manifest-sha SHA --pod-decks A.json --swap SLOT:REMOVE:ADD --blocks 8 --out NEW_DIR
sh scripts/engine-env.sh python3 -B scripts/rework-baseline.py ensure
python3 -B scripts/blocker-probe.py run --base origin/main
```

`--decklist FILE` schema: JSON object with string `name` and `cards` array of `{oracle_id: string, quantity: int, is_commander: bool, name?: string | null}` (at least one `is_commander: true`; unknown card keys reject).

### Batched NumPy environment

Build `mtg_env.VecEnv`:

```sh
PYO3_PYTHON=/usr/bin/python3 sh scripts/engine-env.sh cargo build --locked -p mtg-env
```

## Storage and cleanup

`scripts/inputs.py` (`import`, `verify`, `path`, `materialize`) stores immutable inputs at `~/.local/share/mtg-ecosystem/inputs/sha256/<hex>` (`MTG_INPUT_STORE` overrides). Remove detached worktrees with `git worktree remove --force`. `ENGINE_CACHE_MAX_GIB` bounds `target/engine`.

Rebuild Pool B from locked inputs:

```sh
cache=$(python3 scripts/inputs.py materialize mtgjson)
archive=$(python3 scripts/inputs.py path "$CURRENT_ARCHIVE_NAME")
python3 packages/game-engine/rl/poolb.py "$cache/mtgjson" RECORDS BLOCKERS OUT "$archive"
```
