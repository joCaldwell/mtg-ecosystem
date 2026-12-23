# Engine and parser foundation plan

Kind: Active plan (delete when S1–S8 are done; move Work rules to `docs/game-engine-development.md` first).

**Goal (Josh, 2026-11-30):** Any Commander deck takes at most a couple of hours of card work. Direction only, never graded; no card or deck count target.

## Binding principles

- **One path:** TS grammar → Rust resolver/checker → KIR → evaluator. No lowerers, shims, bridges or card-name dispatch.
- **No mechanic-named variants:** `review-diff` fails any new mechanic-named KIR, `Reason` or interpreter-stage variant above merge base.
- **`BuiltinId`:** only for non-decomposable primitives, citing the CR.
- **Authority:** Rust is sole semantic authority; TS owns printed syntax.
- **Accounting:** anything unaccounted rejects the identity with a located diagnostic. Leaks or replay breaks block at any yield.
- **Frozen inputs:** frozen data and pinned CR. Supported = checked at `Executes`, deterministic, witnessed.

## Foundation systems

Order is S1–S7 with S8 in parallel. Keyword tails are data; one rules entry per keyword.

| System | Covers |
| --- | --- |
| **S1 references and bindings** | Antecedents, context refs, uniform object operands, player groups, simultaneous per-player actions |
| **S2 resolution flow** | Optional / "if you do", choices and linked values, hidden-zone selection, compound instructions, dynamic amounts |
| **S3 events and history** | Trigger event matching, game-history queries, stack objects |
| **S4 continuous effects** | Layers, granted/quoted abilities, conditions, durations, attachment, object filters |
| **S5 replacement, zones, permissions, tokens and targeting** | Replacement/prevention, zone-change instructions, casting/play permissions, token definitions, targeting |
| **S6 costs, mana and counters** | Cost terms, mana production/spending riders, counters |
| **S7 combat and turns** | Combat rules, turn structure, untap-step rules |
| **S8 printed-text accounting** | Proving every printed word and symbol is read |

## Work rules

- **Composable primitives:** extend shared operands, verb signatures, event roles and checker rules; no single-wording variants or parallel authorities. Generalize touched machinery when complete and tested; one coherent change per PR.
- **Grammar and witnesses:** grammar lowers or rejects at a location. General constructs need two unrelated producers; one runtime witness test covers both as table rows. Adding a `Reason` gets a sim/env policy arm in the same PR.
- **Interpretation:** check every plausible reading against frozen text and pinned CR. One counterexample invalidates; ties keep the located rejection.
- **Tiers:** preserve the `Executes` / `HeadlessQualified` / `Search` / `Hosting` ladder ([tiers](game-engine-architecture.md#derived-capability-tiers)). Work gates on `Executes`. At most one unconsumed groundwork PR ahead of a consumer.
- **Plans:** Multi-PR work, KIR primitives, `Reason`s or contract changes need a short plan in agent-state (deleted once landed) tested against two real attack cases. Answer six questions:
  1. Outcome: what becomes possible, simpler or correct, plus governing rules.
  2. Approach: where each piece lives (parser, compiler, KIR, engine) and real choices.
  3. Boundaries: what is covered and why each rejection is a real boundary.
  4. Fit: what it replaces (which PR) or keeps (why), and cross-lane sharing.
  5. Contracts: archive cuts, SDK/observation changes, privacy, replay and recovery.
  6. Order and risks: PR order/consumers, hardest real cases, open questions (blocking vs deferred).
- **Reviews and gates:** One review pass and one gate per PR ([development](game-engine-development.md#inner-loop-and-one-gate)). `review-diff` fails any new mechanic-named variant above merge base and lists KIR/SDK diffs; reviewers inspect its final-HEAD output and check five random archive cards per claimed concept.

## Measurement

No per-PR metric. The probe is diagnostic. Milestone checks are unscored and reported to Josh unedited. Archive: one pinned Scryfall source parsed by the current parser.

## Compatibility

Wire, SDK and IR change in place; update `packages/game`, `packages/game-ui` and `packages/game-engine/rl` in the same PR.
