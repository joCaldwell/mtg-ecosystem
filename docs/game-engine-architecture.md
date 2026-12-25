# Engine architecture

Kind: Architecture.

Use the [2026-11-06 Comprehensive Rules](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt) pinned in [inputs.lock.json](../inputs.lock.json).

## Pipeline

TS grammar → Rust resolver/checker → KIR → evaluator. Rust alone decides semantics. No legacy or parallel lowerers, bridges, competing authorities or card-name dispatch. Profiles select data. Store keyword tails as data with one rules entry per keyword. Reject the identity with a location for anything unaccounted or any qualifier mismatched to its carrier.

## Kernel IR

Resolve only `Instruction::Kernel` admitted by `kir::check`. Never name new KIR, `Reason` or interpreter-stage variants after mechanics. Reserve `BuiltinId` for indivisible primitives with CR citations.

### Verb signatures

Extend the verb family’s `VerbDesc`, leaving the checker walk alone. Unexecuted producers yield absence, never zero. Zone changes mint distinct incarnations. Never carry a pronoun across zones without proving the successor. Last-known information is read-only. Illegal targets supply nothing at resolution (CR 400.7, 608.2b–c, 608.2h). Never count filtered hand or library contents (CR 400.2).

### Resolving frame

Take one step per rule unit. Reject forged answers. Offer `Decline` for hidden-zone choices except mandatory choices independent of hidden characteristics. Those require as many picks as possible.

## Derived capability tiers

Support requires deterministic, witnessed `Executes`. Preserve independent [reviews](../packages/game-engine/crates/contracts/src/kir/tiers.rs) for `HeadlessQualified`, `Search` and `Hosting`. Pod legality is separate (CR 903.3–903.5). A pod has two to six players: [`Seating`](../packages/game-engine/crates/view/src/visible/seating.rs) alone says who is a seat and who comes next, and `Seats` holds one value for each. The learning environment takes four only.

## Runtime invariants

- Keep `mtg-core` free of compiler dependencies, I/O, clocks, OS randomness and `unsafe`. Use copy-on-write transactions and ChaCha20 streams. Never expose seeds. Public reads stay pure. Tracing cannot change behaviour. Policies never decide legality. Leaks or replay failures block at every yield.
- Apply each functioning replacement instance once. Let the affected player or controller order competing replacements. Re-evaluate after each. Commit atomically (CR 614.5, 616.1). Publish committed occurrences only through `publish_actuals`.
- After state-based actions, stack triggers in APNAP order, skipping departed players (CR 603.3, 704.3, 800.4i).

## Capacity faults

Roll back the failing step. Never invent a rules outcome.

## Catalogs and build identity

Review capability derivation for new IR fields. Never hand-edit generated catalogs or `Definition.source_labels`. Require exact engine build and catalog identities for recovery, search, simulation and private artifacts. The host owns `SERVER_BUILD_ID`.

```sh
npm run engine:dev -- build -p mtg-sim --bin mtg-sim
SIM=target/engine/debug/mtg-sim
F=packages/game-engine/tests/fixtures
$SIM catalog build "$F/catalogs/composition.json" [--write]
$SIM catalog extract ARCHIVE.jsonl "$F/provenance.json" NAME_OR_ORACLE_ID
$SIM catalog verify ARCHIVE.jsonl "$F/provenance.json"
```

Commit parser changes before building a cut.

```sh
PREVIOUS_ARCHIVE=$(python3 -B scripts/inputs.py current-archive)
python3 -B scripts/archive-cut.py build "$CUT"
python3 -B scripts/archive-cut.py register "$CUT" --fixture "$ORACLE_ID" --sim "$SIM"
python3 -B scripts/archive-cut.py report "$PREVIOUS_ARCHIVE" "oracle-ast-${CUT}.jsonl"
```

For a new Scryfall snapshot run `sh scripts/engine-env.sh node scripts/build-paper-evidence.ts DEFAULT_CARDS BULK_MANIFEST OUTPUT`. Manually lock Oracle Cards, Default Cards and evidence. Import each with `python3 scripts/inputs.py import FILE`, commit and add `--oracle NAME --paper-evidence NAME` to the cut build.
