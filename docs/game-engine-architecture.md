# Engine architecture

Kind: Architecture.

The Rust engine compiles frozen Oracle text to checked Kernel IR (KIR) and runs
finite, deterministic Commander matches, native simulation and local hosting.
[Foundation plan](game-engine-rework.md) owns goals and active work; this file
owns invariants, pipeline and code map. Paths are under
`packages/game-engine/crates/` unless noted.

Rules baseline: frozen [2026-09-25 Comprehensive Rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt),
SHA-256 `8d860e451f20f38865b725b42d82feb714c725373dd8f3b32b8652b3eeb070ca`.
Card names, Oracle IDs and profile names identify witnesses and admission data,
never mechanics.

## Pipeline

```text
archive cut (TS AST + printed evidence)
  → Rust intake (verify printed evidence, decode generated AST)
  → resolver (block account, references, antecedents, step producers)
  → compose (lower every printed ability to KIR, or reject whole card)
  → kir::check (scope, sorts, verb signatures, capabilities, tiers)
  → catalog (schema-1 Definitions) → profile/pod admission → core evaluator
```

- **Intake.** Accepts only registered cuts and verifies
  [printed evidence](#rust-printed-evidence) before reading any row. Lowerers
  read only generated `mtg-oracle-ast` types (`scripts/generate-rust-ast.ts`)
  through the [archive decoder](oracle_parser.md#ast-archive), decoding the whole
  block.
- **Resolution.** TypeScript records what was printed and where; Rust decides
  what it refers to. The block account (`compiler/src/compose/block_account.rs`,
  `compiler/src/resolution.rs`) proves every reference, printed step and token
  against a closed `Ref` vocabulary. Pronouns resolve only to a target or step
  result—never to an evaluated/derived entry, and never across a zone change
  creating a new incarnation (CR 400.7, 608.2c). Normalized lines must equal
  parsed blocks; unaccounted text is invalid.
- **Composition.** Lowers each block via `compiler/src/rules/` (dispatching step
  AST `effect` tags to `rules/verbs/`). Capabilities, schema, labels and source
  blocks come from shared assembly (`compiler/src/assemble.rs`), never per-card
  or per-family validators.
- **Rejection.** Any miss rejects the complete identity with a located typed
  detail: `ref:<role>:<block kind>`, `verb:<effect>:<detail>`,
  `operand:<kind>:<shape>`, `bindings:*`, `kind:<…>`, `keyword:<name>` and,
  transitionally, `cell:<surface>:<detail>` ([tiers](#derived-capability-tiers)).
  "May", "up to", "if"/"unless", printed numbers and keywords must match their
  AST carriers or reject.
- **Admission.** Supported only when the complete checked definition earns
  `Executes`. Profiles and pods select data, never rules.

Diagnostics: `mtg-compiler` examples `composition_gaps ARCHIVE`, `ast_decode ARCHIVE`,
`inspect -- ARCHIVE NAME`, and `mtg-sim catalog coverage` (`blockers.tsv`).
Hand-built test rows lower via `tests::synthetic_compile` (`cfg(test)`); new IR
structs start from `contracts/src/builders.rs`.

## Kernel IR

`Instruction::Kernel { node: kir::Node, source_block: u32 }` is the sole
executable instruction (`contracts/src/kir/` owns refs, operands, verbs, control
nodes, trigger events, statics and history queries; the same operand supplies
quantities and predicates).

`kir::check(node, env)` (`contracts/src/kir/check/mod.rs`) is the sole admission
decision: in one walk it proves scope and sorts, checks operand classes against
verb signatures and native procedures, and derives capabilities and tiers; every
branch and leaf must pass. JSON Schema describes wire structure only. Add a
typed operand, capability and tested rules operation only where the algebra
cannot express a mechanic; `BuiltinId` permits follow the
[one-path principle](game-engine-rework.md#binding-principles). The core
evaluator (`core/src/engine/kir/`) executes checked nodes; remaining side routes
are [open debt](game-engine-rework.md#open-engineering-debt).

### Verb signatures

`kir::signatures` (`contracts/src/kir/signatures.rs`) types every evaluated
verb: slot field/role, sort, cardinality, quantity/zero policy, zone, read time,
object use (live incarnation, event snapshot or current-or-last-known), absence
behavior (skip member, skip verb or reject; CR 608.2b), accepted operand classes
and added capabilities.

- **Slots by operand class.** A slot admits any in-scope operand of an accepted
  class; no row pairs a verb with a specific reference. One verb-independent
  classifier maps a resolved reference and AST site to a class; `Env` tracks
  context, announced targets, triggering event, X, checked cost and lexical
  bindings. Required capabilities are the union over verb, operand classes,
  distribution and projections.
- **Distribution** is admitted per verb separately from operand acceptance
  (`Single`, `EachSequential`, `EachSimultaneous`, `CollectThenSimultaneous` for
  APNAP choice collection, CR 101.4).
- **Projections.** Each `(verb, StepRole)` has one declared projection reflecting
  the actual result after replacement. `Ref::StepResult` resolves to one
  unambiguous earlier producer in the nearest enclosing `Seq` (reached only
  through `If`, `Optional`, `IfPays`, `UnlessPays` bodies, including decision
  reads; CR 608.2c). **Absent is not zero:** an unexecuted producer yields
  `Resolved::Absent` with its reason; one that ran and affected nothing yields an
  empty result.
- **Last-known information** answers reads only and never authorizes acting on a
  new incarnation (CR 400.7, 608.2h). Hand and library contents are never
  filtered-counted (CR 400.2); illegal targets at resolution supply nothing
  (CR 608.2b).

### Resolving frame

`Frame::Kernel`'s `Task` chain keeps lexical paths, scoped bindings and results
keyed by `(path, iterations)`. `core/src/engine/frame.rs` matches every frame
variant exhaustively. `validate_kernel_task` checks saved steps/projections, and
`assert_recoverable` proves recovery at quanta `1` and `u64::MAX` in every trace
mode:

1. One step is one rule unit: commit at most one batch or install one ask (no
   large-budget fast path).
2. Persist any value that can change between quanta on first read.
3. Advance result, batch and cursor in one `RulesTxn` stage so suspension never
   repeats a committed write.
4. Restore authenticates address, stage, iteration membership and output
   dominance, rejecting stale, forged, cross-invocation or duplicate answers.
5. Candidates order by public facts then viewer handle, never raw ID. Hidden-zone
   choices always raise with Decline. Bindings/results never enter observations;
   mid-instruction frames are never search roots.

## Derived capability tiers

Definitions earn the tiers shared by all checked execution paths and required
capabilities (`contracts/src/kir/tiers.rs`): `kir::check` derives kernel
qualification and `kir::surface_tiers` adds capability reviews. New execution
paths start at `Executes`. Card names, Oracle IDs and profiles play no part.

| Tier | Earned when | Admits to |
| --- | --- | --- |
| `Executes` | executor + rules test | dynamic headless pods (runtime fault = pod `RulesFault`) |
| `HeadlessQualified` | pod parity corpus + state validation + snapshot round trips | `--analytics-out` and paired runs |
| `Search` | hidden-information behavior reviewed for sampler | profiles requesting search |
| `Hosting` | every raised decision has source labels + client control | profiles requesting hosting |

The three tiers above `Executes` are independent; rejections report
`UnreviewedCapabilities` or `UnqualifiedExecution`.

**Transitional surface matrix:** `Executes` is still gated per surface in
`contracts/src/kir/tiers/executes.rs` (missing rows reject as
`cell:<surface>:<detail>`) until retired ([open debt](game-engine-rework.md#open-engineering-debt)).
Until then, admitting an existing instruction in another stack-object kind is one
`executes.rs` row plus a witness, not a new variant.

## Runtime invariants

Core (`core/`) imports only IR and permitted-view contracts: no compiler/parser,
I/O, clocks, OS randomness, async inference or `unsafe`
(`scripts/engine-structure-check.py` enforces boundaries). Physical IDs, zone
incarnations, stack IDs, owners, default control and explicit grants stay
distinct; every zone change mints a new incarnation (CR 400.7). Quantities are
exact with checked arithmetic; frames, inputs, events and outcomes serialize as
data; clones are independent.

- **Transactions.** Each rule step or accepted input stages on copy-on-write
  `RulesTxn` (`core/src/engine/api/game.rs`, `state/txn.rs`); `Game::transact`
  publishes per-seat knowledge before install and discards on failure. Debug
  builds verify cached publications, history charges and transactions against a
  full projection.
- **Atomicity.** Rule mutations stage atomically. Simultaneous groups require
  independent read/write footprints (unsupported composition faults). Loss
  candidates freeze before simultaneous departures, cleanup and adjudication.
- **Deterministic randomness.** Each shuffle or seat-local random draw uses its
  own ChaCha20 stream keyed by match seed, domain, seat and ordinal
  (`core/src/engine/setup.rs`). Declined shuffles draw none; seeds and library
  order never enter public streams.
- **Tracing.** `Game::with_trace` modes never alter rules behavior, retained
  charge or state digest; diagnostics never enter semantic hashes or permitted
  views.
- **E1: canonical actuals, one writer.** Every rules occurrence is one actual
  (`core/src/engine/actuals.rs`: `EventId`, `GroupId`, `Origin`, `Lineage`,
  `Facet`). `publish_actuals` is the single writer—committing state and LKI,
  reducing history to one `LedgerDelta`, reconciling control/zones, matching
  triggers/delayed watchers and binding step results in that order (with or
  without listeners), with trace/views projected afterwards. Origins answer cost
  accounting (CR 118.11, 606.4); lineage records the original proposal and
  applied replacements, last being producer (CR 614.16). Each member carries at
  most one facet per kind (entries count once whether moved or created); the
  reducer runs identically when nothing matches.
- **History.** The ledger retains current and previous turn by turn number and
  distinguishes combats by occurrence identity; match-time ordinals stop at the
  matched occurrence. Cast rows commit with payment, recording selected costs and
  actual mana spent; announcement reads its staged phase before that row exists.
  Restore verifies live occurrence references and replays accepted inputs.
- **Trigger matching.** Abilities may observe alternatives within one functioning
  zone; the checker exposes scalar roles shared across alternatives. Matching
  uses committed members, coalesces overlapping alternatives on one member, and
  retains grouped entries/damage by event or recipient. Counter thresholds
  compare before/after balances, including placement on entry.
- **E2: replacement before commit.** Replacements are proposed, matched (each
  functioning instance once per member, CR 614.5), chosen (affected object's
  controller orders, CR 616.1; simultaneous members in APNAP order), transformed,
  recorded in lineage, re-evaluated (CR 616.1f) and committed atomically
  (`core/src/engine/replacement.rs`). Nothing is repaired post-commit; the
  proposed event stays original; failed replay faults with no write. Prospective
  entrants evaluate via private `ProspectiveEntry` (ordinary layers; no handles,
  history or timestamps; CR 614.12).
- **Priority, stack and SBAs.** `advance(Budget)` suspends without changing
  rules meaning. Announcement, payment and resolution have no internal priority;
  targets precede costs and costs lock at CR 601.2f. Triggers collect from typed
  actuals (generic departure never implies dies), freeze controllers/actors/incarnations,
  wait through SBAs and Commander choices, then stack in APNAP order (CR 603.3,
  704.3); intervening conditions recheck on resolution (CR 603.4). Event player,
  source controller, invocation controller and recipient never interchange.
  Commander returns are resumable continuations, never priority windows.
  Concessions process before work or queries.
- **Invocations.** Each has one owner holding source LKI: its stack entry, or
  `rules.detached` while resolving (CR 608.2m, 113.7a). Frames reference
  invocations by `StackId` and hold progress only.
- **Multiplayer & hidden info.** Library looks stay private except printed
  reveals. Departed players use LKI (CR 800.4i); their objects never return and
  their choices skip rather than redirect.
- **Decisions.** Protocol 2 embeds `Decision` in the acting viewer's
  `Observation`; answers use decision-local indices and the host submits opaque
  `ValidatedResponse`. Public reads/queries mint no handles, publish no history
  and never mutate state.
- **Policy boundary.** Simulator policies read only `VisibleObject` and
  `PermittedView` via `mtg_core::query` (unpublished facts return `Unknown`);
  policies never decide legality. `engine-structure-check.py` bars rules code
  (`core/src/engine.rs`, `core/src/engine/`) from referencing `core/src/mana_advice.rs`.
- **Hosting boundary.** Host owns auth, HTTP, OS/SQLite, clocks and resources;
  seeds, snapshots, receipts, raw IDs, sidecars, internal traces, other seats'
  histories and global private counters stay hidden ([hosting](game-engine-server.md)).

### Capacity faults

Ceilings in `core/src/engine/capacities.rs` are resource boundaries, never claims
that every game fits:

- Exhaustion yields a tagged serializable `RuleFault`; the staged step rolls back
  keeping only the fault and frame. **A capacity or budget fault never invents a
  win, draw, loss, truncation or partial mutation.**
- Exceeding the history budget during final visibility refresh rolls back even a
  provisional win/draw; the host reports the resource fault with no result.
- Retained history charges canonical encoded bytes (identical across targets and
  trace modes).
- Catalog names, schema versions, card identities and profile flags never select
  or bypass capacities.
- **Cast-trigger fanout preflight:** Trigger producers reserve capacity against
  stack, pending triggers and available trigger/stack IDs. All emissions for an
  occurrence publish together; overflow rolls back the occurrence with the typed
  fault. Pod admission checks deck legality and projected catalog.

## Catalogs and build identity

### IR and build identity

`mtg_contracts::CURRENT_IR_VERSION` is fixed at **1**. Shapes evolve in place
under strict validation and are re-pinned (no legacy decoders or per-feature
schema gates; version an incompatible format only for external consumers).
`core/src/formats.rs` owns separate core wire/persistence versions, pinned by
`formats_tests`.

`Definition::requirements` is exhaustive over enum variants, not struct fields—
new IR fields require reviewing capability derivation. Catalog outputs and
`Definition.source_labels` are regenerated, never hand-edited.

Engine build identity (`mtg_contracts::engine_build_input` via leaf crate
`mtg-build-id`) hashes production engine Rust sources, manifests, lock, toolchain
and settings (excluding tests, fixtures, generated outputs and server source; the
server owns `SERVER_BUILD_ID`). `main` installs it via
`mtg_core::install_build_identity` (uninstalled processes use `BuildIdentity::TEST`,
which never matches native artifacts). **Exact build and catalog identity fence
recovery, search, simulation and private artifacts**; mismatches reject.

### Profiles and admission

Profiles are strict build-embedded JSON under `tests/fixtures/profiles/` naming a
catalog manifest, default decks, commander policy (one dated
`commander-banned-*.json`) and `hosted`/`search` tier requests. Four-seat
admission enforces CR 903.3–903.5 independently of execution support. Dynamic
decks from `mtg-sim catalog build-ir ARCHIVE --out DIR` (bulk format 2) carry
headless `Executes` admission only; consumers verify producer, manifest pin and
payload proofs on load.

### Archive cuts

Archive tools use the current R7 registration; the full archive stays in the
[input store](game-engine-development.md#storage-and-cleanup). `accepted-archives.json`
pins header/archive/record bytes; `provenance.json` maps checked-in fixtures at
`cards/<oracle-id>.json`:

```sh
npm run engine:dev -- build -p mtg-sim
SIM=target/engine/debug/mtg-sim
$SIM catalog build packages/game-engine/tests/fixtures/catalogs/composition.json [--write]
$SIM catalog extract ARCHIVE.jsonl packages/game-engine/tests/fixtures/provenance.json 'Exact Card Name' oracle-id
$SIM catalog verify ARCHIVE.jsonl packages/game-engine/tests/fixtures/provenance.json
```

#### Register a cut

`python3 scripts/archive-cut.py` owns cuts (`build` parses the locked snapshot;
`register` reruns D0, extracts `--fixture ORACLE_ID` witnesses, regenerates
catalog goldens and updates registration atomically; `report` lists changed rows
and affected witnesses). Record the predecessor path before promoting and rebuild
`mtg-sim` afterwards:

```sh
sh scripts/engine-env.sh npm run engine:dev -- build -p mtg-sim --bin mtg-sim
PREVIOUS_ARCHIVE=$(python3 -B scripts/inputs.py path "$CURRENT_ARCHIVE_NAME")
python3 -B scripts/archive-cut.py build "$CUT"
python3 -B scripts/archive-cut.py register "$CUT" --fixture "$ORACLE_ID" --sim target/engine/debug/mtg-sim
python3 -B scripts/archive-cut.py report "$PREVIOUS_ARCHIVE" "oracle-ast-${CUT}.jsonl"
```

#### Rust printed evidence

Intake accepts a registered schema-5 cut only when its printed schema, vocabulary
and generator pins match the compiled decoder. Before card assessment,
`compiler/src/ingest/schema5.rs` and `ingest/printed/` verify archive/source/AST/evidence
bindings, normalization, physical token ranges, block partitions, fact
containment and the archived ability array against block ASTs ([wire format](oracle_parser.md#ast-archive)).
Run the frozen verifier with `MTG_PRINTED_VERIFIER_ROWS` set to the pinned R7 archive:

```sh
sh scripts/engine-env.sh npm run engine:dev -- test -p mtg-compiler --lib frozen_printed_verifier -- --ignored --nocapture
```

### Frozen-input compile

`sh scripts/compile-oracle.sh --inputs FROZEN_MANIFEST --out NEW_DIR` runs the
whole-archive compile (`identity --inputs FROZEN_MANIFEST` checks cached inputs).
Only the manifest's pinned inputs (`tests/fixtures/compile-inputs-*.json`, newest
R7 is current) affect bytes; fresh generation fails if checkout parser differs
from the pin. Output matches `build-ir` plus `outcomes.jsonl` and
`compile-manifest.json`, published via one atomic no-replace rename.

## Search (deferred)

Native search admits only `commander-foundations-v1` (open-decklist) and is
paused until training resumes.

### Permitted capture and information constraints

- A sealed capture holds no real state, game, fork, snapshot, journal, private
  physical map, true RNG or secret seed-bound digest; identity hashes only
  permitted facts and complete ordered permitted history.
- Every future-relevant field comes from permitted facts, complete hypotheses or
  a documented invariant; unsupported roots, history or visibility reject at
  capture (never replaced by another root or full-state fork).
- Sampled worlds use a fresh namespace with no real hidden IDs and yield
  identical observations for identical permitted facts until visibly diverging;
  other players' real private histories are never copied.
- Real-game, sample and fork receipts/work never cross-authorize; ordinary
  restore rejects sample origins.
- Sampling streams derive from a public job seed and versioned domains; real
  match seeds and worker scheduling are forbidden inputs.

Root-projection reconstruction is [open debt](game-engine-rework.md#open-engineering-debt).
Exact build and catalog identity fence search; new compiler support does not
admit it.

## Code map

| Crate | Owns |
| --- | --- |
| `contracts` | Card IR schema 1 (`src/lib.rs`), KIR (`src/kir/`), checker (`kir/check/`), tiers, archive pins, builders |
| `compiler` | Intake (`src/ingest/`), resolution (`src/resolution*`), composition (`src/compose/`), lowering (`src/rules/`), assembly, catalog/bulk/coverage |
| `oracle-ast` | Generated Rust AST and printed-evidence decoder (never hand-edited) |
| `core` | Deterministic rules (`src/engine/`), permitted-view mana planner (`src/mana_advice.rs`), queries, formats, embedded profiles, `testkit` |
| `view`, `observe` | Permitted wire values, decision `Reason`s, tensor encoding |
| `sim` | `mtg-sim`: play, policies, pods, analytics, paired benches, search, catalog CLI |
| `env` | PyO3 batched NumPy env (`python/mtg_env.pyi` owns its contract) |
| `witness` | Dev-only frozen-source runtime witnesses (`--test cards`) |

| To add | Touch |
| --- | --- |
| Verb or operand | `contracts/src/kir/{verbs,signatures}.rs`, `check/<verb>.rs`; `compiler/src/rules/verbs/`; `core/src/engine/kir/exec/` |
| Reference or antecedent | `contracts/src/kir/refs.rs`; `compiler/src/compose/block_account.rs`, `references.rs`, `rules/verbs/referent.rs`, `resolution.rs` |
| Control node or choice | `contracts/src/kir/nodes.rs`; `core/src/engine/kir/control.rs`, `frame.rs` |
| Trigger event | `contracts/src/kir/events.rs`; `compiler/src/compose/events.rs`, `rules/triggers.rs`; `core/src/engine/{triggers,actuals}.rs`, `api/event_vocabulary.rs` |
| Static / continuous effect | `contracts/src/kir/statics.rs`; `compiler/src/rules/statics.rs`; `core/src/engine/{effects,ability_layers}.rs`, `layers/` |
| Cost term | `compiler/src/compose/costs.rs`, `costs/`; `core/src/engine/{costs,casting,payments,stack_costs}.rs` |
| Replacement / entry rule | `core/src/engine/{replacement,battlefield_entry}.rs` |
| Tier / surface row | `contracts/src/kir/tiers.rs`, `tiers/executes.rs` (transitional) |
| Decision | `view/src/model.rs` `Reason`, plus policy arm in `sim/src/policy/` |
| Test | [Test topology](game-engine-development.md#engine-test-topology) |
