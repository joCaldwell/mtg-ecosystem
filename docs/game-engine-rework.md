# Engine and parser foundation plan

Kind: Active plan. Delete it once the eight foundation systems and the open
engineering debt below have landed, after moving their contracts into the
[architecture](game-engine-architecture.md) and owning manuals.

One rules compiler from frozen Oracle text to checked Kernel IR. This is the
canonical plan for engine and parser capability work.

**Goal (Josh, 2026-11-30).** Build a general, reusable parser, compiler and
engine foundation, so that getting **any** Commander deck working takes at most a
couple of hours of card-specific work. That is direction, never a target: no work
is estimated or graded in hours. The Pool B 150-of-157 training gate is off;
Josh will set training timing later. Groundwork PRs with few or no immediate
card gains are expected.

## Binding principles

- **One path.** Every catalog definition comes from text: TS printed grammar →
  Rust resolver/checker → checked KIR → evaluator. No legacy lowerers,
  compatibility shims, dual readers, bridges, parity tables or card-name
  dispatch. Every end-state guardrail count stays at **0**: audited kernel cells,
  routing-ladder recognizer pairs, compiler mirror rejection sites, binder fields
  and mechanic-named variants of `Verb`, `DelayedEvent`, `ProposedEvent`,
  `Reason` and interpreter stages. Only declared, non-decomposable
  rules-defined primitives become `BuiltinId` permits, each with its CR citation.
  Coverage never
  justifies a shim: a family that cannot migrate cleanly rejects explicitly and
  re-earns support through the one path.
- **Rust is the sole semantic authority.** TypeScript owns the printed language:
  ingestion, normalizer, lexer, grammar, face and ability structure and the
  [printed-fact schema](oracle_parser.md#ast-archive) that generates the Rust
  decoder. A mention records what appeared and where; its referent is a Rust
  decision. Rust enumerates candidates from printed facts, checks domain,
  cardinality, chooser, timing, visibility, lifetime, zone incarnation and
  producer/result identity, binds results to what actually happened after
  replacement, type-checks every verb against its signature and derives
  execution capabilities.
- **Complete or reject.** A missing rider, leftover clause, ambiguous candidate
  or unsupported rule rejects the whole identity with a typed diagnostic at its
  source location. Wrong or silently incomplete semantics, privacy leaks and
  determinism or replay breaks block a PR at any yield.
- **Exact data.** Exact card data and the pinned Comprehensive Rules; never
  model memory or a live refresh.

**Supported.** A whole legal card counts once when its frozen identity has a
complete checked definition, the build validates it at `Executes`, and its
admitted instructions have deterministic implementations and rules witnesses.
Record the source, rules, build, catalog and capabilities behind the result.

## Foundation systems

The all-blocker probe groups every compile blocker on the current archive into general
concepts. Eight systems cover the 29 general concepts; all eight are needed,
because the long tail of concepts each blocks 300–1,000 cards. Work them in
dependency order; S8 can run in parallel.

| System | Covers |
| --- | --- |
| **S1 references and bindings** | Antecedents, context references, uniform object operands, player groups and per-player simultaneous actions |
| **S2 resolution flow** | Optional and "if you do" flow, choices and linked chosen values, hidden-zone selection, compound instructions, dynamic amounts |
| **S3 events and history** | Trigger event matching, game-history queries, stack objects |
| **S4 continuous effects** | Layers, granted and quoted abilities, conditions, durations, attachment, object filters |
| **S5 replacement, zones, permissions, tokens and targeting** | Replacement and prevention, zone-change instructions, casting/play permissions, token definitions, targeting |
| **S6 costs, mana and counters** | Cost terms, mana production and spending riders, counters |
| **S7 combat and turns** | Combat rules, turn structure, untap-step rules |
| **S8 printed-text accounting** | Proving every printed word and symbol is read |

After the systems, the per-mechanic tail (keywords, named keyword actions,
minigames, card frames) is handled as data over these systems: one rules entry
per keyword, not a new system.

## Work rules

- **General composable primitives.** Extend the shared operand algebra, verb
  signatures, event roles and checker rules. No single-keyword or
  single-wording KIR variants, checker arms or parallel authorities. A shape the
  checker admits for one fixed filter, event or wording is debt to fold into the
  owning system, not a pattern to copy.
- **Generalize while touching.** When a PR touches shared machinery, it may
  generalize it if the generalized semantics are complete and tested; keep each
  PR one coherent change.
- **Grammar.** A new production or AST generalization must reach a typed
  lowering or a located Rust rejection. Parse-only and AST-generality work is
  fine on those terms ([parser manual](../packages/oracle-parser/AGENTS.md)).
- **Witnesses.** A new general construct needs witnesses from two unrelated
  producers. Groundwork may use synthetic AST/KIR witnesses until real cards
  lower through it; from then on the witnesses are exact frozen-source cards.
  Prefer shared invariant tests to per-card matrices. Any new decision `Reason`
  needs a sim/env policy arm in the same PR.
- **Interpretation rules.** For ambiguous text and disputed rules, start from
  every plausible reading, the exact frozen text, the pinned rules and applicable
  authoritative rulings. A discourse rule must be uniform, documented, and
  checked against every affected frozen identity with competing readings and
  negatives. One counterexample invalidates it; if evidence cannot choose,
  keep the located rejection.
- **Tiers.** Keep the `Executes` / `HeadlessQualified` / `Search` / `Hosting`
  ladder ([tiers](game-engine-architecture.md#derived-capability-tiers)), because
  search and hosting need it later. Foundation work is gated only on `Executes`;
  higher tiers are earned when training or hosting resumes.
- **Who decides (Josh, 2026-11-30).** A planner session decides what is done
  next and why. It writes a queue in agent-state that a second model reviews once;
  anything still contested goes to Josh. The lead only coordinates: it starts
  lanes from the queue, assigns reviewers, routes cross-lane issues and merges
  after gates, and may fix a broken main or gate without waiting for the queue.
  Lanes are typed: capability, correctness or structure. Structure covers
  duplicate paths, cleanup and development speed (faster checks, verification
  tooling). A speed item names a measured cost (gate or test time, a flaky
  test, a recurring review bug class) and never drops a check without saying
  what replaces it. Changes to how agents work together go to Josh as drafts.
- **Plans.** Multi-PR work, a new KIR primitive, a new `Reason` or a public
  contract change needs a short plan before its first PR. The lead approves it
  for coordination concerns only, and a fresh one-shot design reviewer tries to
  break it with two real cards or rules cases of its own choosing. There is no
  template; the plan answers:
  1. Outcome: what becomes possible, simpler or correct, and the rules it rests
     on if behaviour changes.
  2. Approach: where each part lives (parser, compiler, KIR, engine) and the
     real choices made.
  3. Boundaries: what is covered, and why each rejection is a real boundary.
  4. Fit: what it replaces (in which PR) or keeps (and why), and what it shares
     with other lanes. "Nothing" is a valid answer.
  5. Contracts: card-data cuts, public SDK or observation changes, privacy,
     replay and recovery. "None" if internal.
  6. Order and risks: PR order and what uses each PR, the hardest real cases,
     and open questions marked blocking or deferred to a named PR.

  Revise only when the approach, a boundary or a contract changes, or a
  replacement slips. Plans live in agent-state and are deleted when the work
  lands. Other work uses its pre-flight note as the plan.
- **Pre-flight per PR.** Before coding, a short note covers the slice, the
  limitation removed, the consumer, the witnesses and any
  departure. Only departures need approval: an unplanned KIR variant, an extra
  split or a wire change.
  At most one unconsumed groundwork PR sits ahead of a real consumer.
- **Reviews and gates.** One review pass and one gate per PR
  ([development](game-engine-development.md#inner-loop-and-one-gate)). The lead
  assigns reviewers and rotates them at system boundaries. The reviewer reruns the guardrails on the final head and, for a claimed
  concept, checks five random archive cards from it: each lowers or rejects with a
  located reason.

## Measurement

There is no per-PR metric (Josh, 2026-11-30). The
[all-blocker probe](game-engine-development.md#measurement-and-deck-work) is a
diagnostic for finding example cards and seeing where blockers cluster. No PR,
review, ranking or report is judged by probe deltas or card counts, and no work
is framed by them. Lanes never change the probe's classification.

- **Milestone check after each finished piece of planned work.** A fresh evaluator with no lane history
  draws two decks from a private held-out pool, seeded by the merge SHA. It
  compiles them, plays a few seeded games and spot-checks compiled cards against
  Oracle text. It sorts every blocked card as an unbuilt system, a hole in a
  finished system, or card-specific (only if it can be sketched from existing
  parts). The check has no pass/fail. The report goes to Josh unedited, and the
  planner decides whether a gap reopens work. Planned work is not finished
  without this report.

## Archive cuts and certification

**Direction (Josh, 2026-11-30).** The target state is one pinned Scryfall
source, parsed by the current parser, with regression tests on what changed.
R5 and R6 retire as live inputs, and cut registration (D0–D2 byte diffs,
per-cut registration) and the TS↔Rust printed-evidence certification
(P1–P10) become lighter. Today's [cut registration](game-engine-architecture.md#register-a-cut)
and [intake](game-engine-architecture.md#rust-printed-evidence) are in the
architecture.

## Compatibility

Schema, versioning and artifact fencing follow [IR and build identity](game-engine-architecture.md#ir-and-build-identity).
Preserve or version the embedded abilities JSON and its verified provenance
hash; regenerate affected schemas and SDK validators. Game SDK and observation
changes need no approval from Josh (2026-11-30): change them in place, list the
names added and removed in the PR, and update every in-repo consumer (game,
game-ui, RL) in the same PR.

## Open engineering debt

Paths are under `packages/game-engine/crates/`.

- **Per-surface admission matrix**
  ([tiers](game-engine-architecture.md#derived-capability-tiers)). Direction: admit
  any well-typed composition the checker resolves, and retire shape-specific
  tier carve-outs.
  S3 owns event, history and stack announcement rows. S4 owns continuous-effect and attachment rows. S5 owns zone, permission, linked-exile and target rows. S6 owns cost, mana and mode-payment rows and removes the matrix after its last row is replaced.
- **One executor.** Some ordinary leaves still use the flat executor, and
  optional target destruction keeps a standalone route beside the shared
  signature evaluator ([Kernel IR](game-engine-architecture.md#kernel-ir)). Move
  them onto the evaluator and delete the side routes.
- **Search reconstruction.** Sampled worlds must preserve public counters,
  attachments, relative timestamps, mana permissions and turn facts from the
  [root projection](game-engine-architecture.md#permitted-capture-and-information-constraints);
  unsupported history and visibility reject at capture. Needed when search
  resumes.
