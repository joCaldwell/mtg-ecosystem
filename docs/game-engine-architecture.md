# Engine architecture

Kind: Architecture.

Rules baseline: frozen [2026-11-06 Comprehensive Rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt), SHA-256 `524f5195a1e5f54bb13c735edf399ac717a4458e2713f398d1a3e6877186b829`. Card names identify witnesses, never mechanics; profiles select data.

## Pipeline

`cut → intake → resolver → compose → kir::check → catalog → admission → evaluator`

- **Pronouns and qualifiers:** Pronouns never cross a zone change (CR 400.7, 608.2c). Qualifiers must match their carriers or reject.

## Kernel IR

`Instruction::Kernel` is the sole resolving instruction; `kir::check` is the sole admission checker.

### Verb signatures

- **Verb families:** `Verb::family` names the `kir::check` module that describes a verb (`VerbDesc`: operands, audit, nesting, capabilities, step facts). A new or extended verb edits its family module, not the walk in `check/mod.rs`.
- **Absent ≠ zero:** an unexecuted producer yields absent, not `0`.
- **Last-known information:** LKI is read-only (CR 400.7, 608.2h).
- **Hidden zones and targets:** hand and library contents are never filtered-counted (CR 400.2). Illegal targets at resolution supply nothing (CR 608.2b).

### Resolving frame

- Advance one step per rule unit.
- Reject forged answers.
- Hidden-zone choices offer `Decline`, except a mandatory choice whose eligibility reads no hidden characteristic (manifest dread): it requires as many as are possible.

## Derived capability tiers

Support derives strictly along four tiers: `Executes`, `HeadlessQualified`, `Search`, `Hosting`.

## Runtime invariants

- **Core purity:** `mtg-core` has no compiler, I/O, clocks, OS randomness or `unsafe`. Every zone change mints a distinct incarnation (CR 400.7).
- **Transactions and RNG:** Copy-on-write `RulesTxn`; ChaCha20 streams; seeds are never public; tracing is behaviour-neutral.
- **Event pipeline:** `publish_actuals` (E1) is the sole state writer. Replacements (E2) apply once per functioning instance (CR 614.5), order by affected controller (CR 616.1), re-evaluate (CR 616.1f) and commit atomically.
- **Triggers and reads:** Triggers stack in APNAP order after SBAs (CR 603.3, 704.3); departed players are skipped (CR 800.4i). Public reads are pure. Policies never decide legality.

## Capacity faults

Capacity faults never invent a rules outcome; the failing step rolls back cleanly.

## Catalogs and build identity

- **IR shapes:** Change in place; added fields require reviewing capability derivation. Never hand-edit generated catalog outputs or `Definition.source_labels`.
- **Identity fences:** Exact engine build identity (`mtg-build-id`, installed via `mtg_core::install_build_identity`) and catalog identity fence recovery, search, simulation and private artifacts. The host owns `SERVER_BUILD_ID`.
- **Pod admission:** Four-seat admission enforces CR 903.3–903.5 independently of execution support.

Catalog and cut commands:

```sh
npm run engine:dev -- build -p mtg-sim
SIM=target/engine/debug/mtg-sim
$SIM catalog build packages/game-engine/tests/fixtures/catalogs/composition.json [--write]
$SIM catalog extract ARCHIVE.jsonl packages/game-engine/tests/fixtures/provenance.json 'Exact Card Name' oracle-id
$SIM catalog verify ARCHIVE.jsonl packages/game-engine/tests/fixtures/provenance.json
```

Register a cut:

```sh
sh scripts/engine-env.sh npm run engine:dev -- build -p mtg-sim --bin mtg-sim
PREVIOUS_ARCHIVE=$(python3 -B scripts/inputs.py path "$CURRENT_ARCHIVE_NAME")
python3 -B scripts/archive-cut.py build "$CUT"
python3 -B scripts/archive-cut.py register "$CUT" --fixture "$ORACLE_ID" --sim target/engine/debug/mtg-sim
python3 -B scripts/archive-cut.py report "$PREVIOUS_ARCHIVE" "oracle-ast-${CUT}.jsonl"
```

Each fixture set (`tests/fixtures/` and `tests/fixtures/witness-only/`) registers its cut in `accepted-archives.json` and rules in `provenance.json`. After verifying the archive, `extract` writes only `cards/<oracle_id>.json` and its single-line reviewed pin in `provenance/<oracle_id>.json`. `register` re-extracts and verifies every set in one install or refuses.

A new Scryfall snapshot: lock the Oracle Cards, Default Cards and `build-paper-evidence.ts --locked` outputs by hand, `inputs.py import` each, commit, then `archive-cut.py build "$CUT" --oracle NAME --paper-evidence NAME`. D0 then matches rows by Oracle identity; the receipt lists each changed row's kind (`added`, `printed`, `exclusion`, `parse`, `source`) and `removedRows`.

Printed verifier (with `MTG_PRINTED_VERIFIER_ROWS` pointing at the pinned archive):

```sh
sh scripts/engine-env.sh npm run engine:dev -- test -p mtg-compiler --lib frozen_printed_verifier -- --ignored --nocapture
```

### Frozen-input compile

```sh
sh scripts/compile-oracle.sh --inputs FROZEN_MANIFEST --out NEW_DIR
```
