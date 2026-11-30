# Oracle text parser

The hand-written TypeScript parser at `packages/oracle-parser` owns normalization,
syntax AST and printed evidence. This guide owns parser syntax, archive
contracts and ingestion. The [package manual](../packages/oracle-parser/AGENTS.md)
owns local development constraints and commands. Rust owns semantic analysis,
lowering and executable Card IR.
[System architecture](../README.md#system-architecture) · [Catalog admission](game-engine-catalogs.md)

## Pipeline and public API

```text
Oracle text → normalize → ability blocks → lex → parse → typed AST
```

`parseOracleText(text, cardName?, context?)` returns the discriminated
`ParseCardResult` in [ast.ts](../packages/oracle-parser/src/ast.ts) (no separate
JSON Schema). Successful cards have aggregate `abilities`; failures have only
per-block `lines`, keeping successful blocks and diagnostics. `lines[].text` is
normalized, not an original source span. `ok: true` means supported productions
consumed every block; it is not semantic certification, and unknown syntax never
becomes raw executable text.

`normalizeOracleTextTracked` returns the same physical lines, with their UTF-8
byte ranges and a sparse edit map from decoded Oracle text to normalized lines
joined by LF. Copies are implicit. Edits identify punctuation, whitespace and
reminder removal, self-names, pronouns, and literal names. Removed reminders keep
their original ranges. `projectNormalizedRange` returns original ranges and
generated quote anchors. `mapToOriginal` returns the enclosing original range.
Reserved characters, invalid Unicode, and rewrites the edit map cannot represent
return the legacy lines with an explicit unmappable reason.

`parseOracleTextWithPrintedEvidence` returns the archive-context parse result
and an inert face sidecar. [The wire schema](../packages/oracle-parser/src/printed/schema.ts)
keeps physical token order and grammar indices, committed production spans,
folded clause ranges, and lexical facts. Target indices count introductions
within the enclosing ability. Removed reminders have original byte ranges
and may supply original-only citations. Hulls locate containers: a hull's
span is exactly the union of its child extents and the attributed clause
runs it lists in `clauses`, disjoint from child extents, so Rust recomputes it. Unlocated nodes flag missing proof. Aliases point to the same printed
operand when coordination shares one subject, duration, or destination.

Implicit evidence identifies an unstated singular target
(`implied-singular-target`), an omitted imperative actor
(`imperative-controller`), or an inferred zone (`default-zone`).
An omitted actor after a printed "you" in the same sentence, and each member
of a "you may" group, aliases that printed "you". When the AST drops that
printed subject (Cruel Ultimatum), the elided actor falls back to
`implicit: imperative-controller`.
Printed pronouns, zone names, and amounts retain their own token spans.
When a later clause changes a recorded node, the parser folds that clause's
tokens into the claim. At finalization the capture compares the node's own
keys, scalar values and primitive array elements with its last recorded snapshot. An uncovered change
increments the mutation audit count and leaves only a hull of child or
folded spans, or an unlocated node when those spans are absent.

Wire version 1 omits `generatedQuotes`. Replay derives generated enclosure
anchors from literal edits whose original slices are unquoted after
punctuation canonicalization. A quoted slice must parse as one JSON string
literal. A literal token's original range remains the
whole edit hull. Lexical and parse failures retain their diagnostic and range.

Each quoted grant has a located wrapper that includes both delimiters. Its
ability body accounts for the interior tokens in grammar order, including
punctuation, even when parsing rewrites a named token's self-reference. A
comma or period moved past a closing delimiter by the lexer belongs to the
enclosing production. Facts inside an ability quote belong to the innermost
located node in that ability. A single grant shared by several AST branches
has one printed enclosure. Other branches can alias the grant wrapper.

Quoted terms keep their enclosing ability's scope. The replayed words
`"legend rule"` are an operand of a legend-rule exemption, and
`"bands with other"` names the keyword family in an ability removal. Both
delimiters must be in the span or attributed clause that covers the term.
The containing production must cover the complete clause around the quote,
including `the … doesn't apply` or `all … abilities`. Facts inside the term
retain their printed location and innermost containing owner.
The lexer treats literal names as single tokens in recognized name slots.

## Responsibilities and invariants

- Normalize punctuation, reminder text and exact-case self-references, preserving
  newlines; malformed parentheses remain errors. A complete-input `CardNameCatalog`
  supplies card, face and token names; grammar rejects unknown or ambiguous names.
- Lines ordinarily delimit abilities. Modal headers own all following bullet,
  Spree `+` or weighted `{P}` lines; consume every option or fail the block. An
  instruction-only self-replacement paragraph joins its preceding spell block
  (CR 614.15).
- Lexing never drops unknown characters; a `null` parser result restores cursor
  and elided-subject context through `Cursor.attempt`.
- Diagnostics come from the original classifier attempts; farthest-failure token
  locations are not original character offsets.

## Data contracts

The [Scryfall adapter](../scripts/lib/scryfall.ts) validates consumed fields and
preserves the rest. [Card objects](https://scryfall.com/docs/api/cards) and
[bulk data](https://scryfall.com/docs/api/bulk-data) distinguish printing `id`
from `oracle_id`; reversible faces carry Oracle identities. Missing/null Oracle
text differs from present empty text. `oracle_cards` selects representative
printings, not a complete set/printing index.

Corpus calls pass each face's `typeLine` (so permanent text cannot pass as a
one-shot spell), layout and complete `cardNames` catalog. The validator and archive
retain source provenance. Product,
backend and SDK contracts stay separate from this AST.

### AST archive

The [R7 writer](../scripts/archive-r7.ts) produces compact LF-terminated JSONL.
Its schema-5 manifest declares `executable: false` and pins the corpus, paper
evidence, parser source, rules, scope, printed contract, name catalog and
capture counts. Its `baseline` pins the header and file hashes of the cached
R6 grammar-batch-2 cut. Each R7 cut's compile-input fixture owns its input pins; the
[newest](../packages/game-engine/tests/fixtures/compile-inputs-grammar-batch-r7-2.json)
is the current one.

Each row retains the complete Scryfall object, source index, Oracle identity
and source hash. The writer emits rows in input order:

- `excluded` records a scope or duplicate reason.
- `parsed` records every face result and the hash of the array of face abilities.
- `unsupported` records face results and diagnostics. Missing or null text is
  explicit `missing-oracle-text`; empty text can parse successfully.

Rows in scope append `printed` and `printedSha256`, the hash of the exact
serialized evidence value. The ordered digest hashes one line per source row
using `sourceIndex<TAB>oracleIdentity<TAB>printedSha256-or-excluded<LF>`.
The name catalog digest hashes distinct original spellings in UTF-8 byte order,
each followed by LF.

`scripts/generate-rust-ast.ts` generates the AST, printed schema and vocabulary
types used by Rust. The schema and vocabulary pins hash compact UTF-8 JSON
descriptors with sorted declarations, fields, cases and vocabulary entries.
The generator pin hashes the generator source bytes. Before lowering, Rust
verifies edit replay, token spans, quote order, node locations, fact ownership
and target scope. [Rust printed evidence](game-engine-catalogs.md#rust-printed-evidence)
owns that intake contract and records the three accepted generator identities.

`PrintedCard::decode` and `PrintedFace::decode` read original JSON and locate
omitted, null, unknown and malformed values with RFC 6901 pointers. They reject
duplicate keys, enforce unsigned 32-bit wire integers and check tuple arity
and range order. Rust's Serde field order can differ from the archive writer's
order, so decoder round trips establish JSON value equality.

Write an R7 candidate with the pinned local snapshots and a fresh output path:

```sh
sh scripts/engine-env.sh node scripts/archive-parser.ts \
  --legacy-baseline generated/oracle-ast-grammar-batch2-candidate.v3.jsonl \
  --output generated/oracle-ast-r7-NEW-candidate.jsonl
```

A later R7 cut adds `--legacy-rows changed`; its D0 lists every changed row.

`--input PATH`, `--paper-evidence PATH` and `--rules PATH` select the frozen
local inputs. The rules path defaults to
`.scryfall-cache/ComprehensiveRules-20260925.txt`. Cached R5 and R6 archives
remain read-only. The writer verifies existing content-addressed snapshots
and publishes the candidate exclusively after the header and original source
and evidence snapshots are visible. A parser or printed generator identity
change during generation prevents publication.

D0 and per-cut registration are transitional: the
[direction](game-engine-rework.md#archive-cuts-and-certification) is one pinned
source parsed by the current parser with regression tests on what changed. Until
that follow-up lands, cuts still pass D0. D0 streams the candidate and the pinned R6 baseline. It checks the baseline
header hash, file hash and length, then requires exact row bytes after removing
the four retired binder fields from each R6 row. Exclusions retain their full
bytes. D0 independently checks source and AST hash preimages, the source record
chain, compact printed JSON and field order, the evidence envelope, the ordered
printed digest and its summary. `--legacy-baseline PATH --verify-candidate PATH`
runs D0 against an existing candidate. The receipt includes the R7 registry
pins, baseline identity, evidence counts, elapsed time and largest raw line.

For future grammar batches, `--legacy-rows changed` permits canonical in-scope
rows with the same source and passing hash checks. The header's acceptance
counts must agree with the candidate rows. The receipt lists each changed row
in `changedRows`, including its before and after statuses. Exclusions still
require byte equality. Rust acceptance and registration follow the
[catalog contract](game-engine-catalogs.md#catalog-source-and-commands).

For cached R6 capture comparisons,
`python3 scripts/check-printed-regressions.py BASELINE CANDIDATE PREVIOUS`
reports changes at the same AST paths. It rejects lost token coverage,
downgrades from recorded, alias or implicit evidence, and blocks that stop
reading. Newly read or reparsed blocks are listed separately, and alias
coverage follows the canonical occurrence.

### Executable output boundary

Rust owns Card IR schema 1 and its validation; archive schemas are independent.
`mtg-sim catalog build-ir ARCHIVE --out DIR` publishes whole-archive bulk IR
([bulk admission](game-engine-catalogs.md#bulk-headless-admission)); per-set output
would need complete set membership. Generated `packages/card-data/sets/` is never
hand-edited or committed; engine catalogs remain small reviewed source fixtures.

## Ingestion

These root scripts are independent of the deck-builder's ingestion and database.
`npm run ingest` requests the Scryfall bulk manifest with descriptive User-Agent
and Accept headers, selects `oracle_cards` and caches `.scryfall-cache/oracle-cards.json`.
A cache younger than 24 hours is reused only after complete validation. Downloads
stream to a unique adjacent temporary file and publish by rename after
validation; any failure keeps the prior corpus.

The reader supports gzip JSONL manifests and historical JSON arrays without
reserializing fields or numeric spellings; invalid UTF-8, truncated gzip or
multiple records per line reject.

Validation and archive require `.scryfall-cache/paper-printing-evidence.json`,
which ingestion does not create. Scope
`paper-printing-evidence-non-silver-non-acorn-v2` requires an eligible nonsilver,
nonacorn paper printing of each Oracle identity; a representative's `digital`
flag alone does not exclude it, and no Un-set is classified wholesale. Token,
double-faced token, emblem, art-series, planar, vanguard and scheme layouts are
excluded and counted separately; all other unsupported cards are failures. Empty
text is valid; missing/null face text fails. Legacy v1 scope misused the digital
flag and is not comparable.

Build paper evidence only from an explicitly downloaded, frozen `default_cards`
JSONL file and bulk manifest:

```sh
sh scripts/engine-env.sh node scripts/build-paper-evidence.ts default-cards.jsonl bulk-manifest.json .scryfall-cache/paper-printing-evidence.json
```

The builder refuses an existing output, records one eligible printing per
identity and hashes the complete download. Missing evidence is an error, never a
smaller-denominator fallback.

## Development and verification

The [package manual](../packages/oracle-parser/AGENTS.md#focused-workflow) owns
setup and the gate. Corpus coverage is a separate root check, run only when
relevant:

```sh
sh scripts/engine-env.sh npm run validate
sh scripts/engine-env.sh npm run validate -- --json
```

Validation never refreshes inputs. Reports bind exact corpus, evidence, scope,
Git revision and parser source hash (including dirty changes). Compare only
matching, unchanged corpus/scope and review changed ASTs; reduced coverage may
correct false successes. Before reusing a report, compare its parser source hash to `sourceIdentity()`
in `scripts/validate-parser.ts`. R7 generation includes the archive writer in
its parser source hash.

## Historical checkpoint

The 2026-10-16 checkpoint's 92.27% acceptance is historical, not execution
support. Its pins are in
[the immutable baseline](https://github.com/joCaldwell/mtg-ecosystem/blob/33dcbe9df5c0cc7fef5f8d67f97adb85a3af4cdb/docs/oracle_parser.md#source-qualified-checkpoint-and-remaining-work)
and its audits remain under `.scryfall-cache/{checkpoint11-review.json,checkpoint11-grammar-gain-audit-coverage.json,archive-checkpoint11-independent-audit.json}`;
reused archives identify their checkpoint by manifest hashes, not path.
