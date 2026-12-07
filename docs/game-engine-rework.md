# Engine and parser foundation plan

Kind: Active plan. Delete once the eight foundation systems and open engineering
debt below land, after moving durable contracts into
[architecture](game-engine-architecture.md) and owning manuals.

Canonical plan for engine and parser capability work: one rules compiler from
frozen Oracle text to checked Kernel IR.

**Goal (Josh, 2026-11-30).** Build a general, reusable parser, compiler and
engine foundation so getting **any** Commander deck working takes at most a
couple of hours of card-specific work. This is direction, not a target: never
estimate or grade work in hours. The Pool B 150-of-157 training gate is off
(Josh will set training timing later). Groundwork PRs with few or no immediate
card gains are expected.

## Binding principles

- **One path.** Every catalog definition comes from text: TS printed grammar →
  Rust resolver/checker → checked KIR → evaluator. No legacy lowerers,
  compatibility shims, dual readers, bridges, parity tables or card-name
  dispatch. End-state guardrail counts stay **0**: audited kernel cells,
  routing-ladder recognizer pairs, compiler mirror rejection sites, binder fields,
  and mechanic-named variants of `Verb`, `DelayedEvent`, `ProposedEvent`,
  `Reason` and interpreter stages. Only non-decomposable rules primitives become
  `BuiltinId` permits (each citing its CR rule). Coverage never justifies a shim:
  reject explicitly and re-earn support through the one path.
- **Rust is the sole semantic authority.** TypeScript owns printed syntax and
  the [printed-fact schema](oracle_parser.md#ast-archive) generating the Rust
  decoder; mentions record what appeared and where. Rust resolves referents,
  checks domain/cardinality/chooser/timing/visibility/lifetime/incarnation/producer
  identity, binds post-replacement results, type-checks verbs against signatures
  and derives capabilities.
- **Complete or reject.** Any missing rider, leftover clause, ambiguous referent
  or unsupported rule rejects the whole identity with a located typed diagnostic.
  Wrong/incomplete semantics, privacy leaks and determinism or replay breaks
  block a PR at any yield.
- **Exact data.** Use frozen card data and pinned Comprehensive Rules; never
  model memory or live refreshes.

**Supported.** A legal card counts once when its frozen identity has a complete
checked definition validated at `Executes` with deterministic implementations and
rules witnesses (recording source, rules, build, catalog and capabilities).

## Foundation systems

The all-blocker probe groups compile blockers on the current archive into 29
general concepts across eight systems; all eight are required because long-tail
concepts each block 300–1,000 cards. Work in dependency order (`S8` in parallel):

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

Per-mechanic tails (keywords, named keyword actions, minigames, card frames) then
layer as data over these systems—one rules entry per keyword, not a new system.

## Work rules

- **General composable primitives.** Extend shared operand algebra, verb
  signatures, event roles and checker rules. No single-keyword or single-wording
  KIR variants, checker arms or parallel authorities; fixed-filter/wording
  carve-outs are debt to fold into the owning system.
- **Generalize while touching.** Generalize touched shared machinery when
  complete and tested; keep each PR one coherent change.
- **Grammar.** New productions or AST generalizations must reach typed lowering
  or a located Rust rejection; parse-only/AST-generality work is fine on those
  terms ([parser manual](../packages/oracle-parser/AGENTS.md)).
- **Witnesses.** New general constructs need witnesses from two unrelated
  producers (synthetic AST/KIR until real cards lower, then exact frozen-source
  cards). Prefer shared invariant tests over per-card matrices. Any new `Reason`
  needs a sim/env policy arm in the same PR.
- **Interpretation rules.** For ambiguous text or disputed rules, examine every
  plausible reading against exact frozen text, pinned rules and authoritative
  rulings. Discourse rules must be uniform, documented and checked across every
  affected frozen identity with competing readings and negatives; one
  counterexample invalidates them, and ties keep the located rejection.
- **Tiers.** Keep the `Executes` / `HeadlessQualified` / `Search` / `Hosting`
  ladder ([tiers](game-engine-architecture.md#derived-capability-tiers)).
  Foundation work gates on `Executes`; higher tiers resume with training/hosting.
- **Who decides (Josh, 2026-11-30).** A planner session writes the next-work
  queue in agent-state; a second model reviews it once, escalating contested
  items to Josh. The lead only coordinates (starts lanes from the queue, assigns
  reviewers, routes cross-lane issues, merges after gates, and fixes broken
  `main`/gates immediately). Lanes are `capability`, `correctness` or `structure`
  (duplicate paths, cleanup, development speed—speed items state a measured cost
  and never drop a check without naming its replacement). Process changes go to
  Josh as drafts.
- **Plans.** Multi-PR work, new KIR primitives, new `Reason`s or public contract
  changes need a short plan before PR 1. The lead approves coordination only; a
  fresh one-shot design reviewer tries to break it with two real cards or rules
  cases of its own choosing. Answer six points (no template):
  1. Outcome: what becomes possible, simpler or correct, plus governing rules.
  2. Approach: where each piece lives (parser, compiler, KIR, engine) and real choices.
  3. Boundaries: what is covered and why each rejection is a real boundary.
  4. Fit: what it replaces (which PR) or keeps (why), and cross-lane sharing ("Nothing" is valid).
  5. Contracts: archive cuts, SDK/observation changes, privacy, replay and recovery ("None" if internal).
  6. Order and risks: PR order/consumers, hardest real cases, open questions (blocking vs deferred to a named PR).

  Revise only when approach, boundaries, contracts or replacement timing change.
  Store plans in agent-state and delete once landed. Simpler work uses its
  pre-flight note.
- **Pre-flight per PR.** Note slice, limitation removed, consumer, witnesses and
  any departure. Only departures need approval (unplanned KIR variant, extra
  split, wire change). At most one unconsumed groundwork PR may sit ahead of a
  real consumer.
- **Reviews and gates.** One review pass and one gate per PR
  ([development](game-engine-development.md#inner-loop-and-one-gate)); lead
  rotates reviewers at system boundaries. The gate's `review-diff` phase fails
  on any guardrail row above base; reviewers read its output at the final HEAD
  and check five random archive cards from any claimed concept (each must
  lower or reject with a located reason).

## Measurement

No per-PR metric (Josh, 2026-11-30). The
[all-blocker probe](game-engine-development.md#measurement-and-deck-work) is a
diagnostic for finding examples and blocker clusters—never grade PRs, reviews or
rankings by probe deltas or card counts, and lanes never edit probe classifications.

- **Milestone check (required to finish planned work).** A fresh evaluator with
  no lane history draws two decks from the private held-out pool seeded by the
  merge SHA, compiles them, plays seeded games and spot-checks compiled cards
  against Oracle text. It classifies blocked cards as unbuilt system, hole in a
  finished system, or card-specific (sketchable from existing parts). No
  pass/fail; the unedited report goes to Josh, and the planner decides whether to
  reopen work.

## Archive cuts and certification

**Direction (Josh, 2026-11-30).** Converge on one pinned Scryfall source parsed
by the current parser with regression tests on diffs, retiring R5/R6 as live
inputs and lightening cut registration (D0–D2) and printed-evidence certification
(P1–P10). Current procedures live in
[cut registration](game-engine-architecture.md#register-a-cut) and
[intake](game-engine-architecture.md#rust-printed-evidence).

## Compatibility

Versioning and artifact fencing follow
[IR and build identity](game-engine-architecture.md#ir-and-build-identity).
Preserve or version embedded abilities JSON and its provenance hash; regenerate
affected schemas and SDK validators. Game SDK and observation changes need no
Josh approval (2026-11-30): update in place, list added/removed names in the PR,
and update every in-repo consumer (`game`, `game-ui`, RL) in the same PR.

## Open engineering debt

Paths under `packages/game-engine/crates/`:

- **Per-surface admission matrix** ([tiers](game-engine-architecture.md#derived-capability-tiers)):
  admit any checker-proved composition and retire shape-specific carve-outs (S3:
  event/history/stack announcement; S4: continuous effects/attachment; S5:
  zone/permission/linked-exile/target; S6: cost/mana/mode-payment, then remove
  the matrix).
- **One executor:** Move remaining flat-executor leaves and standalone optional
  target destruction onto the shared signature evaluator
  ([Kernel IR](game-engine-architecture.md#kernel-ir)) and delete side routes.
- **Search reconstruction:** Preserve public counters, attachments, relative
  timestamps, mana permissions and turn facts in sampled worlds from the
  [root projection](game-engine-architecture.md#permitted-capture-and-information-constraints)
  (reject unsupported history/visibility at capture); needed when search resumes.
