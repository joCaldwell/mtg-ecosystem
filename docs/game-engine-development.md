# Engine development

Kind: Agent rules.

## Enter a task

Inspect status, branch, HEAD and base. Use `origin/main` for independent work and the assigned base for dependent work.

```sh
git status --short --branch
sh scripts/engine-env.sh node scripts/engine-doctor.ts --json
sh scripts/engine-env.sh node scripts/check-engine.ts --plan
```

Ask Josh only about unresolved product intent, unauthorized destructive actions or inaccessible credentials. Never change expected rules outcomes without source and Comprehensive Rules review, even after failures.

## Work rules

Josh’s goal (2026-11-30) is at most a couple of hours of card work for any Commander deck. No grading, card/deck targets or per-PR metrics. Probes are diagnostic. Send Josh unedited, unscored milestone results.

- Check all plausible readings against frozen text and pinned CR. One counterexample rules out a reading. Reject ties with a location.
- Extend shared operands, verb signatures, event roles and checker rules. No single-wording variants. Generalize touched machinery once complete and tested. Witness two unrelated producers per general construct as rows in one runtime test. Add sim/env policy arms with each new `Reason`.
- Gate on [Executes](game-engine-architecture.md#derived-capability-tiers). One coherent change per PR. At most one groundwork PR may await a consumer. Change wire, SDK or IR alongside `game`, `game-ui` and `game-engine/rl` in one PR.
- Plan multi-PR work, KIR primitives, `Reason` and contract changes briefly in agent-state. Test against two real attack cases. Delete on landing. Answer six questions.

1. What becomes possible, simpler or correct under which rules?
2. What belongs in parser, compiler, KIR and engine? What are the alternatives?
3. What’s covered? Why is each rejection necessary?
4. Which PR does this replace? What stays, why, and what’s shared across lanes?
5. What changes for archive cuts, SDK, observations, privacy, replay and recovery?
6. What’s the PR and consumer order? Which cases are hardest? Which questions block or wait?

## Toolchain setup

Native hosting requires Linux. Bootstrap only missing or broken tools. Override with `MTG_ENGINE_TOOLCHAIN_ROOT`.

```sh
sh scripts/engine-bootstrap.sh
sh scripts/engine-env.sh npm run check:engine:tooling
```

## Choose focused checks

- Docs only. Run `npm run check:docs` and `git diff --check`. List omissions.
- Recovery, snapshot, sim-pod or harness changes require `npm run check:engine:slow`.
- Set deadlines for live attempts. Escalate after three failed rounds. Never retry until green.

### Inner loop and one gate

Iterate with `npm run check:engine` or `npm run engine:dev -- ACTION SELECTOR`. Use explicit Python filenames. One gate per PR and one review, or several at the end of a big task. At final HEAD reviewers inspect `npm run check:engine:review-diff` output and check five random archive cards per claimed concept.

```sh
sh scripts/engine-env.sh python3 -B scripts/review_diff.py --identical  # refactors
npm run finish -- -m MSG -b BODY_FILE --gate [-- FILES...]
```

`--gate` runs `check:engine:gate` against the `origin/main` merge base (all phases if missing). `MTG_ENGINE_GATE_NO_CACHE=1` bypasses caches. Finish commits named/staged files with `-m`, requires `-b` for new drafts and never force-pushes, pushes main, merges or polls CI.

## Client scenario frames

After merging, fill and fetch on one machine at the same revision (default `origin/main`). Use fixture UUIDs and [scenario syntax](../packages/game-engine/crates/witness/src/scenario.rs). Omit `--scenario` for binaries alone. On cache miss send the printed command to the engine lane.

```sh
npm run engine:bin-fill -- --commit REV
npm run engine:frames -- --commit REV --scenario scenario.json --out NEW_DIR
```

## Cargo coordination

Never nest `target/engine` locks in a process tree, pin `CARGO_BUILD_JOBS` or spawn thread pools in test helpers.

## Measurement and deck work

```sh
npm run engine:dev -- build -p mtg-catalog   # compiler-only CLI (try, inspect, show, find, diff, coverage, build-ir; 10-name default bound)
npm run engine:decks -- COMMAND
sh scripts/engine-env.sh python3 -B scripts/rework-baseline.py ensure
python3 -B scripts/blocker-probe.py run --base origin/main
```

[Coverage, stage, play and bench commands](../scripts/engine-decks.py) · [Decklist format](../scripts/stage-deck.py)

### Batched NumPy environment

```sh
PYO3_PYTHON=/usr/bin/python3 sh scripts/engine-env.sh cargo build --locked -p mtg-env
```

## Storage and cleanup

`scripts/inputs.py` stores immutable inputs under `~/.local/share/mtg-ecosystem/inputs/sha256/` (override root with `MTG_INPUT_STORE`). Bound `target/engine` with `ENGINE_CACHE_MAX_GIB`. Remove detached worktrees with `git worktree remove --force PATH`.

Rebuild Pool B from locked inputs.

```sh
cache=$(python3 scripts/inputs.py materialize mtgjson)
archive=$(python3 scripts/inputs.py current-archive)
python3 packages/game-engine/rl/poolb.py "$cache/mtgjson" RECORDS BLOCKERS OUT "$archive"
```
