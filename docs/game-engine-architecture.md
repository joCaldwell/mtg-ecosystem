# Engine architecture

Kind: Architecture.

The Rust engine compiles frozen Oracle text to checked Kernel IR (KIR) and runs
finite, deterministic Commander matches, native simulation and local hosting.
The [foundation plan](game-engine-rework.md) owns the goal and current work;
this file owns the invariants, the pipeline and where code lives. Paths are under
`packages/game-engine/crates/` unless stated.

**Current support is defined by code, not prose:** the checker, its tests and
the all-blocker probe say what works today. Never copy a narrow admitted shape
as a pattern; extend the shared algebra ([work rules](game-engine-rework.md#work-rules)).

The rules baseline is the frozen [2026-09-25 Comprehensive Rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt),
SHA-256 `8d860e451f20f38865b725b42d82feb714c725373dd8f3b32b8652b3eeb070ca`.
Card facts come from exact frozen archive rows and `tests/fixtures` provenance,
never memory or a live refresh. Card names, Oracle IDs and profile names
identify witnesses and admission data, never mechanics.

## Pipeline

```text
archive cut (TS grammar AST + printed evidence)
  → Rust intake: verify printed evidence, decode the generated AST
  → resolver: block account, references, antecedents, step producers
  → compose: lower every printed ability to KIR, or reject the whole card
  → kir::check: scope, sorts, verb signatures, capabilities, tiers
  → catalog (schema-1 Definitions) → profile/pod admission → core evaluator
```

- **Intake.** Rust accepts only registered archive cuts and verifies their
  [printed evidence](#rust-printed-evidence) before reading a row. Migrated
  lowerers read only the generated `mtg-oracle-ast` types
  (`scripts/generate-rust-ast.ts`), decoding the whole containing block and
  keeping omitted, null, unknown and malformed fields distinct.
- **Resolution.** TypeScript records what was printed and where; Rust decides
  what it refers to. The block account (`compiler/src/compose/block_account.rs`,
  `compiler/src/resolution.rs`) proves every reference, printed step and printed
  token against a closed `Ref` vocabulary. Pronouns resolve to a target or a
  step result, never to an evaluated or derived entry, and never across a move
  that changed the object's incarnation (CR 400.7, 608.2c). Normalized source
  lines must equal the parsed blocks; unaccounted text is invalid.
- **Composition.** `compose` lowers each block through `compiler/src/rules/`;
  steps dispatch on the AST `effect` tag to `rules/verbs/`. Capabilities,
  schema, labels and source blocks come from shared assembly
  (`compiler/src/assemble.rs`), never a per-card capability or family validator.
- **Rejection.** Every miss rejects the complete identity with a located,
  typed detail: `ref:<role>:<block kind>`, `verb:<effect>:<detail>`,
  `operand:<kind>:<shape>`, `bindings:*`, `kind:<…>`, `keyword:<name>` and,
  transitionally, `cell:<surface>:<detail>` ([tiers](#derived-capability-tiers)).
  "May", "up to", "if"/"unless", printed numbers and keywords must match their
  AST carriers, or the card rejects.
- **Admission.** A card is supported only when its complete checked definition
  earns `Executes`. Profiles and pods select data, never rules.

Compiler diagnostics: `--example composition_gaps ARCHIVE` lists each card's
blockers, `catalog coverage` publishes them as `blockers.tsv`, `--example
ast_decode ARCHIVE` decodes every face, and `--example inspect -- ARCHIVE NAME`
prints one compile result. Hand-built test rows lower through
`tests::synthetic_compile` (`cfg(test)`); new IR structs start from
`contracts/src/builders.rs`.

## Kernel IR

`Instruction::Kernel { node: kir::Node, source_block: u32 }` is the sole
executable instruction. Under `contracts/src/kir/`: `refs.rs` holds the closed
reference vocabulary; `amount.rs`, `pred.rs` and the `PlayerExpr`/`SetExpr`
operands build values from references; `verbs.rs` defines one game action per
`Verb`; `nodes.rs` composes them (`Do`, `Seq`, `If`, `Optional`, `ForEach`,
`Choose`, `UnlessPays`, `IfPays`, `Delayed`, `Reflexive`);
`events.rs` and `statics.rs` hold trigger patterns and continuous effects.
`history.rs` checks the event, window, player and fields of an occurrence
query. The same operand supplies quantities and predicates.

`kir::check(node, env)` (`contracts/src/kir/check/mod.rs`) is the one admission
decision. In one walk it proves every reference in scope with the required
sort, checks operand classes against verb signatures and native procedures'
typed operands, and derives capabilities and tier qualification from the
operations it proved; every branch and leaf must pass. JSON Schema describes
wire structure only. A new mechanic adds a typed operand, capability and tested
rules operation only where the algebra cannot express it. Only declared, non-decomposable rules primitives become `BuiltinId` permits,
each with its CR citation.

The core evaluator (`core/src/engine/kir/`) runs checked nodes in the resolving
task. Two side routes remain as debt to remove: some ordinary leaves still use
the flat executor without task bindings, and optional target destruction keeps a
standalone route ([open debt](game-engine-rework.md#open-engineering-debt)).

### Verb signatures

`kir::signatures` (`contracts/src/kir/signatures.rs`) types every evaluated
verb. A slot declares its field and role, sort and cardinality, quantity policy
and zero rule, zone, read time and object use (live incarnation, event snapshot
or current-or-last-known), absence behavior (skip the member, skip the verb or
reject, CR 608.2b), accepted operand classes and added capabilities.

- **Slots by operand class.** A slot admits any operand whose class it accepts
  and that resolves in scope. No row names a verb and reference pair. One
  verb-independent classifier maps a resolved reference and its AST site to a
  class; scope is the checker's `Env` (context, announced targets, triggering
  event, X, the checked cost and lexical bindings). Required capabilities are
  the union over the verb, operand classes, distribution and projections.
- **Distribution** is admitted per verb, separately from operand acceptance:
  accepting a player set does not license a simultaneous or divided write.
  `Single`, `EachSequential`, `EachSimultaneous` and `CollectThenSimultaneous`
  (APNAP choice collection, CR 101.4) are the forms.
- **Projections.** A step binds only a declared projection of a dominating
  performed step; each `(verb, StepRole)` has exactly one, and it is the actual
  result after replacement. `Ref::StepResult` resolves to one unambiguous
  earlier producer: a member of the reader's nearest enclosing `Seq`, reached
  only through `If`, `Optional`, `IfPays` and `UnlessPays` bodies (decision
  reads too; CR 608.2c). **Absent is not zero:** a producer that did not run yields
  `Resolved::Absent` with its reason; one that ran and affected nothing yields
  an empty result.
- **Last-known information** answers a read and never authorizes acting on a
  new incarnation (CR 400.7, 608.2h). Hand and library contents are never
  filtered-counted (CR 400.2); targets illegal at resolution supply nothing
  (CR 608.2b).

### Resolving frame

The `Task` chain in `Frame::Kernel` keeps lexical paths, scoped bindings and
results keyed by `(path, iterations)`. `core/src/engine/frame.rs` matches every
frame variant without a wildcard. `validate_kernel_task` checks saved steps and
projections, and recovery is proved by `assert_recoverable` at quanta `1` and
`u64::MAX` in every trace mode:

1. One evaluator step is one rule unit: it commits at most one batch or installs
   one ask. A larger budget takes no fast path.
2. A value that can change between quanta is persisted at first read.
3. The result, its batch and the cursor advance in one `RulesTxn` stage, so a
   suspension never repeats a committed write.
4. Restore authenticates address, stage, iteration membership and output
   dominance, and rejects stale answers, forged or cross-invocation results and
   duplicate selections.
5. Candidates order by public facts, then the viewer's handle, never a raw ID. A
   hidden-zone choice is always raised, with Decline. Bindings and results never
   reach an observation; a mid-instruction frame is never a search root.

## Derived capability tiers

Each definition earns the tiers shared by all of its checked execution paths
and required capabilities (`contracts/src/kir/tiers.rs`). `kir::check` derives
kernel qualification as it proves each operation; `kir::surface_tiers` supplies
reviews earned by named capabilities. New execution paths start at `Executes`.
A card name, Oracle ID or profile plays no part.

| Tier | Earned when | Admits to |
| --- | --- | --- |
| `Executes` | the operation has an executor and a rules test | dynamic headless pods; a runtime fault is the pod's `RulesFault` |
| `HeadlessQualified` | it ran in the pod parity corpus with state validation and snapshot round trips | `--analytics-out` and paired runs |
| `Search` | its hidden-information behaviour is reviewed for the sampler | profiles requesting search |
| `Hosting` | every decision it raises has source labels and a client control | profiles requesting hosting |

The three reviews above `Executes` are independent. A rejected request names
`UnreviewedCapabilities` or `UnqualifiedExecution`. Foundation work is gated
only on `Executes`. A few shapes keep earlier higher-tier reviews; such
carve-outs are status, not design.

**Transitional: the surface matrix.** `Executes` is still decided per surface
(instruction × stack object, target route × stack object, cost × route, event,
static/mana/keyword, kernel node, card shell) in
`contracts/src/kir/tiers/executes.rs`, and a surface without a row rejects as
`cell:<surface>:<detail>`. The direction is to admit any well-typed composition
the checker resolves and retire the matrix
([open debt](game-engine-rework.md#open-engineering-debt)). Until then, opening
an existing instruction in another stack-object kind is one `executes.rs` row
plus a witness, not a new variant.

## Runtime invariants

Core (`core/`) imports only the IR and permitted-view contracts: no
compiler/parser, I/O, clocks, OS randomness, async inference or unsafe code
(`scripts/engine-structure-check.py` enforces the declared boundaries). Physical
IDs, zone incarnations, stack IDs, owners, default control and explicit grants
stay distinct; every zone change creates a new incarnation (CR 400.7).
Quantities are exact and arithmetic is checked. Frames, inputs, events and
outcomes serialize as data; clones are independent.

- **Transactions.** Each rule step or accepted input runs on a copy-on-write
  `RulesTxn` stage (`core/src/engine/api/game.rs`, `state/txn.rs`);
  `Game::transact` publishes each seat's knowledge before installing it, and
  failure discards it. Debug builds check every cached publication, history
  charge and transaction against a full projection.
- **Atomicity.** Complete rule mutations stage atomically. Simultaneous groups
  permit only independent read/write footprints; unsupported composition
  faults. All loss candidates freeze before simultaneous departures, cleanup and
  adjudication.
- **Deterministic randomness.** Each shuffle or seat-local random event draws
  from its own ChaCha20 stream keyed by match seed, domain, seat and ordinal
  (`core/src/engine/setup.rs`). Declined optional shuffles consume none. Seeds
  and library order never enter public streams.
- **Tracing.** No trace mode (`Game::with_trace`) changes rules behavior,
  retained charge or the state digest; diagnostics enter neither semantic hashes
  nor permitted views.
- **E1: canonical actuals, one writer.** Every rules occurrence is one actual
  (`core/src/engine/actuals.rs`: `EventId`, `GroupId`, `Origin`, `Lineage`,
  `Facet`). `publish_actuals` is the single writer: it commits state and
  last-known facts, reduces history to one `LedgerDelta`, reconciles control and
  zones, matches triggers and delayed watchers, and binds step results, in that
  order, with or without a listener; trace and views project afterwards. Origin
  roots answer cost accounting (CR 118.11, 606.4); lineage lists the original
  proposal and each applied replacement, the last being the producer (CR
  614.16). A member carries at most one facet per kind, so an entry counts once
  whether moved or created. The reducer runs identically when nothing matches.
- **History.** The same ledger retains the current and previous turn by
  turn number and distinguishes combats by occurrence identity. Match-time
  ordinals stop at the matched occurrence. Cast rows commit with payment
  and record the selected costs and actual mana spent. Announcement reads
  its staged phase before that row exists. Restore verifies live references
  to retained occurrences and independently replays accepted inputs.
- **Trigger matching.** An ability can observe alternatives with one
  functioning zone. The checker exposes scalar roles shared by every
  alternative. Matching uses committed members and coalesces overlapping
  alternatives on the same member. Grouped matches retain qualifying entries
  or damage by event or recipient. Counter thresholds compare the balances
  before and after placement or removal, including placement on entry.
- **E2: replacement before commit.** A replacement is proposed, matched (each
  functioning instance once per member, CR 614.5), chosen (the affected object's
  controller orders interacting effects, CR 616.1; simultaneous members in APNAP
  order), transformed, recorded in the member's lineage, re-evaluated (CR
  616.1f) and committed as one atomic batch (`core/src/engine/replacement.rs`).
  Nothing is repaired after commit; the proposed event stays the original fact;
  a failed replay faults with no write. Prospective entrants are evaluated
  through the private `ProspectiveEntry` query, which applies ordinary layers
  and consumes no handles, history or timestamps (CR 614.12).
- **Priority, stack and SBAs.** `advance(Budget)` suspends without changing
  rules meaning. Announcement, payment and resolution are separate states with
  no priority inside them; targets are chosen before costs, and costs lock at CR
  601.2f. Triggers collect from actual typed occurrences (a generic departure
  never implies a dies trigger), freeze their controllers, actors and
  incarnations, wait through state-based actions and Commander choices, then go
  on the stack in APNAP order (CR 603.3, 704.3). Intervening conditions recheck at resolution (CR 603.4).
  Event player, source controller, invocation controller and recipient never
  interchange. Commander returns are resumable continuations, never priority
  windows. Concessions are trusted inputs processed before work or queries.
- **Invocations.** Each has one owner holding the source's last-known facts: its
  stack entry, or `rules.detached` while a frame still resolves it (CR 608.2m,
  113.7a). Frames name invocations by `StackId` and hold progress only.
- **Multiplayer and hidden information.** Library looks are private to their
  chooser; others see only what a printed reveal makes public. Information about
  a departed player uses their last known state (CR 800.4i); departed players'
  objects never return and their choices skip rather than redirect.
- **Decisions.** Under Protocol 2 the acting viewer's `Observation` carries the
  `Decision` inline; answers use decision-local candidate indices and the host
  submits the opaque `ValidatedResponse`. Public reads mint no handles and
  publish no history. Any new decision `Reason` (`view/src/model.rs`) needs a
  sim/env policy arm in the same PR.
- **Policy boundary.** Simulator policies read only `VisibleObject` and
  `PermittedView` through `mtg_core::query`; an unpublished fact answers
  `Unknown`. Policies estimate value but never decide legality.
  `engine-structure-check.py` bars rules code (`core/src/engine.rs` and `core/src/engine/`) from referring to the permitted-view mana planner (`core/src/mana_advice.rs`).
- **Hosting boundary.** The host owns auth, HTTP, OS/SQLite, clocks and
  resources. Seeds, snapshots, receipts, raw IDs, sidecars, internal traces,
  another seat's history and global private counters are never exposed
  ([hosting](game-engine-server.md)).

### Capacity faults

Executor resource ceilings live in `core/src/engine/capacities.rs`. They are
resource boundaries, never claims that every game fits:

- Exhaustion produces a tagged, serializable `RuleFault`; the staged step rolls
  back and retains only the fault and its frame. **A capacity or budget fault
  never invents a win, draw, loss, truncation or partial mutation.**
- A step that would finish with a win or draw but exceeds the history budget in
  its final visibility refresh rolls back entirely, including the provisional
  outcome; the host reports the resource fault with no result.
- Retained history is charged by canonical encoded content, identical on every
  target and trace mode.
- Catalog names, schema versions and card identities never select a capacity,
  and profile flags never bypass runtime checks.

#### Cast-trigger fanout preflight

Each trigger producer reserves capacity against the occupied stack, pending
triggers, and available trigger and stack IDs. The rule transaction publishes
all of an occurrence's emissions together. Overflow rolls back the occurrence
and preserves the typed capacity fault. Pod admission checks deck legality and
the projected catalog.

## Catalogs and build identity

### IR and build identity

`mtg_contracts::CURRENT_IR_VERSION` is the sole executable IR authority, fixed
at **1**. Shapes change in place under strict capability and shape validation and
are re-pinned, with no old decoder, version range or per-feature schema gate;
version an incompatible format only when an external consumer needs it. Archive, snapshot, bundle,
public and query formats have separate identities;
`core/src/formats.rs` owns the core wire and persistence versions, pinned by
`formats_tests`.

`Definition::requirements` is exhaustive over enum variants, not struct fields,
so an IR field addition needs a review of capability derivation. Catalog outputs
and `Definition.source_labels` are regenerated, never hand-edited.

The engine build identity (`mtg_contracts::engine_build_input`, computed once in
the leaf `mtg-build-id` crate through `crates/build_identity.rs`) hashes production engine Rust
sources and Cargo manifests, the root manifest and lock, toolchain and settings;
test-only sources, fixtures, generated output and server source are excluded
(the server has its own `SERVER_BUILD_ID`). `main` calls
`mtg_core::install_build_identity` before any engine use; an uninstalled process
uses `BuildIdentity::TEST`, which never matches a native artifact. Snapshots,
saved work and search artifacts stamp and admit `mtg_core::build_id()`. **Exact
build and catalog identity fence recovery, search, simulation and private
artifacts**; mismatches reject.

### Profiles and admission

Profiles are strict JSON under `tests/fixtures/profiles/`, embedded at build
time with no Rust or name selector. A profile names its catalog manifest,
default decks, commander policy (including one dated `commander-banned-*.json`)
and `hosted`/`search` requests, which every definition must earn as tiers.
Four-seat admission enforces Commander deck construction (CR 903.3–903.5)
independently of executable support. Profile, catalog, ban digest and private
configuration bind the pod; profiles never bypass shared rules or capacities.

Dynamic decks from `mtg-sim catalog build-ir ARCHIVE --out DIR` (bulk format 2)
carry headless admission only: every definition must earn `Executes`, and a
consumer verifies the exact producer, manifest pin and payload proofs on load.

### Archive cuts

Single-record and whole-archive compile, bulk, coverage, and catalog tools use
the current R7 registration. The full archive stays outside Git in the
[input store](game-engine-development.md#storage-and-cleanup).
`accepted-archives.json` pins the exact header, archive and record bytes.
`provenance.json` locates each checked-in record at `cards/<oracle-id>.json`.

```sh
npm run engine:dev -- build -p mtg-sim
SIM=target/engine/debug/mtg-sim
$SIM catalog build packages/game-engine/tests/fixtures/catalogs/composition.json [--write]
$SIM catalog extract ARCHIVE.jsonl packages/game-engine/tests/fixtures/provenance.json 'Exact Card Name' oracle-id
$SIM catalog verify ARCHIVE.jsonl packages/game-engine/tests/fixtures/provenance.json
```

#### Register a cut

`python3 scripts/archive-cut.py` owns cuts. `build NAME` parses the locked
Oracle snapshot with the committed parser into a new cached file. Use one
`--fixture ORACLE_ID` per added witness and an `mtg-sim` built with the current
registry. Record the predecessor path before promoting.

```sh
sh scripts/engine-env.sh npm run engine:dev -- build -p mtg-sim --bin mtg-sim
PREVIOUS_ARCHIVE=$(python3 -B scripts/inputs.py path "$CURRENT_ARCHIVE_NAME")
python3 -B scripts/archive-cut.py build "$CUT"
python3 -B scripts/archive-cut.py register "$CUT" --fixture "$ORACLE_ID" --sim target/engine/debug/mtg-sim
python3 -B scripts/archive-cut.py report "$PREVIOUS_ARCHIVE" "oracle-ast-${CUT}.jsonl"
```

Registration reruns D0 against the build receipt and the current predecessor.
The offline promotion commands verify every row, extract every retained and
added witness, and regenerate all reviewed catalog goldens and digests.
Registration replaces the lock entry, registry row, header and compile
manifest and updates provenance and changed witness bytes. A failed write
restores the prior tracked files. The retired archive remains available by
its content-store path. Rebuild `mtg-sim` after registration to embed the new
authority.

The report accepts locked input names or file paths and lists changes in
status, AST or printed evidence, their top-level ability kinds, and affected
witness fixtures. It writes `changed-ids.txt` and commands for comparing
blocker concepts from the checkouts that admit the respective cuts.

#### Rust printed evidence

Intake accepts a registered schema-5 cut only when its printed schema,
vocabulary and generator pins name the compiled decoder. Before card assessment,
the verifier (`compiler/src/ingest/schema5.rs`, `ingest/printed/`) binds the
archive, source, AST and evidence, checks normalization and physical token
ranges, verifies block partitions against the archived result and checks fact
containment. It compares the archived ability array to the block ASTs because
the compiler reads that array. The [parser contract](oracle_parser.md#ast-archive)
owns the wire format and the producer checks. Run the frozen verifier with
`MTG_PRINTED_VERIFIER_ROWS` set to the pinned R7 archive:

```sh
sh scripts/engine-env.sh npm run engine:dev -- test -p mtg-compiler --lib frozen_printed_verifier -- --ignored --nocapture
```

### Frozen-input compile

`sh scripts/compile-oracle.sh --inputs FROZEN_MANIFEST --out NEW_DIR` is the
whole-archive compile; `identity --inputs FROZEN_MANIFEST` verifies cached
inputs. Only the manifest's pinned content (`tests/fixtures/compile-inputs-*.json`;
the newest R7 manifest is current) affects output bytes. The wrapper materializes
the required pins for registered fixture manifests. Fresh generation fails
when the checkout's parser differs from the pin. The archive writer resolves
its own D0 baseline from the input lock. Output is the bulk files
byte-identical to `build-ir`, plus `outcomes.jsonl` and `compile-manifest.json`,
published by one atomic no-replace rename.

## Search (deferred)

Native search admits only `commander-foundations-v1` under its open-decklist
policy and is paused until training resumes. Its information-safety rules bind
any future work:

### Permitted capture and information constraints

- A sealed capture holds no real state, game, fork, snapshot, journal, private
  physical map, true RNG or secret seed-bound digest; private authority never
  enters sampler inputs or hashes. Its identity hashes only permitted facts and
  the complete ordered permitted history.
- Every future-relevant field comes from permitted facts, complete hypotheses or
  a documented invariant. Unsupported roots, history or visibility reject at
  capture; a root is never replaced by another root or a full-state fork.
- Sampled worlds use a fresh namespace with no real hidden IDs; worlds with
  identical permitted facts yield identical observations until they diverge
  visibly. Other players' real private histories are never copied.
- Receipts and work from the real game, another sample or a fork never authorize
  a sample, and vice versa; ordinary restore rejects sample origins.
- Sampling streams derive from a public job seed and versioned domains; real
  match seeds and worker scheduling are forbidden inputs.

Root-projection reconstruction is [open debt](game-engine-rework.md#open-engineering-debt).
Exact build and catalog identity fence search; new compiler support does not
admit it.

## Code map

| Crate | Owns |
| --- | --- |
| `contracts` | Card IR schema 1 (`src/lib.rs`), KIR (`src/kir/`), checker (`kir/check/`), tiers, archive pins and builders |
| `compiler` | Intake (`src/ingest/`), resolution (`src/resolution*`), composition (`src/compose/`), lowering rules (`src/rules/`), assembly, catalog/bulk/coverage |
| `oracle-ast` | Generated Rust AST and printed-evidence decoder (never hand-edited) |
| `core` | Deterministic rules engine (`src/engine/`), permitted-view mana planner (`src/mana_advice.rs`), queries, formats, embedded profiles, `testkit` |
| `view`, `observe` | Permitted wire values, decision `Reason`s, tensor encoding |
| `sim` | `mtg-sim`: play, policies, pods, analytics, paired benches, search, catalog CLI |
| `env` | PyO3 batched NumPy environment (`python/mtg_env.pyi` owns its contract) |
| `witness` | Dev-only frozen-source runtime witnesses (`--test cards`) |

Where to extend each kind of thing:

| To add | Touch |
| --- | --- |
| A verb or operand | `contracts/src/kir/verbs.rs`, `signatures.rs`, `check/<verb>.rs`; lowering in `compiler/src/rules/verbs/`; executor in `core/src/engine/kir/exec/` or the established executor it dispatches to |
| A reference or antecedent | `contracts/src/kir/refs.rs`; `compiler/src/compose/block_account.rs` (the one authority), `references.rs` (its per-block table), `rules/verbs/referent.rs` (lowering), `resolution.rs` |
| A control node or choice | `contracts/src/kir/nodes.rs`; `core/src/engine/kir/control.rs`, `frame.rs` |
| A trigger event | `contracts/src/kir/events.rs`; `compiler/src/compose/events.rs`, `rules/triggers.rs`; matching in `core/src/engine/triggers.rs`, publication in `actuals.rs`, proposed events in `api/event_vocabulary.rs` |
| A static or continuous effect | `contracts/src/kir/statics.rs`; `compiler/src/rules/statics.rs`; `core/src/engine/effects.rs`, `ability_layers.rs`, `layers/` (the CR 613.8 sorter; layers 2 and 4) |
| A cost term | `compiler/src/compose/costs.rs`, `costs/`; `core/src/engine/costs.rs`, `casting.rs`, `payments.rs`, `stack_costs.rs` |
| A replacement or entry rule | `core/src/engine/replacement.rs`, `battlefield_entry.rs` |
| A tier or surface row | `contracts/src/kir/tiers.rs`, `tiers/executes.rs` (transitional) |
| A decision | `view/src/model.rs` `Reason`, plus a policy arm in `sim/src/policy/` |
| A test | See [test topology](game-engine-development.md#engine-test-topology) |
