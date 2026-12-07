# Oracle text parser

Kind: Contract.

The hand-written TypeScript parser (`packages/oracle-parser`) owns normalization,
syntax AST, printed evidence, archive format and ingestion;
[package manual](../packages/oracle-parser/AGENTS.md) owns local workflow. Rust
owns semantic analysis, lowering and executable Card IR
([architecture](game-engine-architecture.md)).

## Pipeline and public API

```text
Oracle text → normalize → ability blocks → lex → parse → typed AST
```

`parseOracleText(text, cardName?, context?)` returns discriminated
`ParseCardResult` ([ast.ts](../packages/oracle-parser/src/ast.ts); no separate
JSON Schema). Success carries aggregate `abilities`; failure carries only
per-block `lines` (retaining successful blocks and diagnostics). `lines[].text`
is normalized, not an original span. `ok: true` means supported productions
consumed every block—not semantic certification, and unknown syntax never becomes
raw executable text.

`normalizeOracleTextTracked` returns the same physical lines with UTF-8 byte
ranges and a sparse edit map to LF-joined normalized lines (copies implicit;
edits tag punctuation, whitespace/reminder removal, self-names, pronouns and
literal names; removed reminders retain original ranges).
`projectNormalizedRange` yields original ranges and generated quote anchors;
`mapToOriginal` yields the enclosing original range. Reserved characters, invalid
Unicode and unrepresentable rewrites return legacy lines with an explicit
unmappable reason.

`parseOracleTextWithPrintedEvidence` returns the archive-context parse result and
inert face sidecar ([wire schema](../packages/oracle-parser/src/printed/schema.ts)):
physical token order, grammar indices, committed production spans, folded clause
ranges and lexical facts. Target indices count introductions within the enclosing
ability; removed reminders retain original ranges for original-only citations.
Container hulls equal the exact union of child extents plus disjoint attributed
`clauses` runs (recomputed by Rust); unlocated nodes flag missing proof; aliases
share one printed operand across coordinated subjects, durations or destinations.

Implicit evidence tags `implied-singular-target`, `imperative-controller` and
`default-zone`. Omitted actors after a printed "you" in the same sentence (and
members of a "you may" group) alias that "you", falling back to
`implicit: imperative-controller` when the AST drops the subject (e.g., Cruel
Ultimatum). Printed pronouns, zone names and amounts keep their own token spans.
Later clauses mutating a recorded node fold their tokens into its claim;
finalization diffs own keys/scalars/primitive arrays against the last snapshot,
incrementing the mutation audit count on uncovered changes and degrading to a
hull (or unlocated node if empty).

Wire version 1 omits `generatedQuotes`: replay derives generated enclosure
anchors from literal edits whose original slices are unquoted after punctuation
canonicalization (quoted slices must parse as one JSON string; literal tokens
keep the full edit hull). Lex/parse failures retain diagnostic and range.

Quoted grants wrap both delimiters; interior ability bodies account for tokens in
grammar order (including punctuation) even when self-references rewrite. Commas
or periods moved past closing delimiters by the lexer belong to the enclosing
production; inner facts attach to the innermost located node; shared grants have
one enclosure with aliases on other branches. Quoted terms (`"legend rule"`,
`"bands with other"`) keep enclosing ability scope: both delimiters must sit in
the covering span/clause, the production must cover the complete clause
(`the … doesn't apply`, `all … abilities`), and inner facts keep their printed
location and innermost owner. The lexer treats literal names as single tokens in
recognized name slots.

## Responsibilities and invariants

- Normalize punctuation, reminder text and exact-case self-references while
  preserving newlines; malformed parentheses error. Complete-input
  `CardNameCatalog` supplies card, face and token names; unknown or ambiguous
  names reject.
- Lines delimit abilities. Modal headers own all following bullet, Spree `+` or
  weighted `{P}` lines (consume every option or fail). Instruction-only
  self-replacement paragraphs join their preceding spell block (CR 614.15).
- Lexing never drops unknown characters; `null` parser results restore cursor and
  elided-subject context via `Cursor.attempt`.
- Diagnostics come from original classifier attempts; farthest-failure token
  locations are not original character offsets.

## Data contracts

[scripts/lib/scryfall.ts](../scripts/lib/scryfall.ts) validates consumed fields
and preserves the rest. Scryfall [card objects](https://scryfall.com/docs/api/cards)
and [bulk data](https://scryfall.com/docs/api/bulk-data) distinguish printing
`id` from `oracle_id`; reversible faces carry Oracle identities; missing/null
Oracle text differs from empty text; `oracle_cards` selects representative
printings, not a complete printing index.

Corpus calls pass each face's `typeLine` (preventing permanent text from passing
as a spell), `layout` and complete `cardNames` catalog. Validators and archives
retain source provenance. Product, backend and SDK contracts stay separate from
this AST.

### AST archive

[scripts/archive-r7.ts](../scripts/archive-r7.ts) writes compact LF-terminated
JSONL. Its schema-5 manifest declares `executable: false`, pins corpus, paper
evidence, parser source, rules, scope, printed contract, name catalog and capture
counts, and pins the cached R6 `grammar-batch-2` baseline. Each R7 cut's
compile-input fixture owns its pins; the newest registered cut is current.

Each row preserves the full Scryfall object, source index, Oracle identity and
source hash in input order:
- `excluded`: scope or duplicate reason.
- `parsed`: every face result and hash of the face-abilities array.
- `unsupported`: face results and diagnostics (missing/null text is explicit
  `missing-oracle-text`; empty text may parse).

In-scope rows append `printed` and `printedSha256` (hash of exact serialized
evidence). The ordered digest hashes `sourceIndex<TAB>oracleIdentity<TAB>printedSha256-or-excluded<LF>`
per row; the name catalog digest hashes distinct original spellings in UTF-8 byte
order, LF-terminated.

`scripts/generate-rust-ast.ts` generates Rust AST, printed schema and vocabulary
types; schema/vocabulary pins hash sorted compact UTF-8 JSON descriptors, and the
generator pin hashes generator bytes ([Rust intake](game-engine-architecture.md#rust-printed-evidence)).
`PrintedCard::decode` and `PrintedFace::decode` read original JSON, locate
omitted/null/unknown/malformed values via RFC 6901 pointers, reject duplicate
keys, enforce `u32` wire integers and check tuple arity/range order; decoder
round trips verify JSON value equality independent of Serde field order.

[`archive-cut.py build`](game-engine-architecture.md#register-a-cut) runs
`packages/oracle-parser/test/printed-capture.test.ts` then `scripts/archive-parser.ts`
over the locked snapshots (`--input`, `--paper-evidence`, `--rules` override
[locked](game-engine-development.md#storage-and-cleanup) paths). The writer
verifies source bytes, publishes exclusively after header/snapshots are visible,
and aborts if parser or generator identity changes mid-run.

D0 (`--verify-candidate PATH`) checks the registered predecessor's header/file
pins and streams rows alongside the candidate: matching source order,
byte-identical exclusions, canonical rows, valid hash preimages, compact ordered
printed evidence, ordered digests and recounted summaries (`changedRows` lists
every in-scope byte change). Fresh compile reproduces the registered archive from
locked sources and header baseline; Rust verifies header, digest and row count
before publishing.

`python3 scripts/check-printed-regressions.py BASELINE CANDIDATE PREVIOUS` compares
R7 captures at matching AST paths, rejecting lost token coverage, evidence
downgrades (recorded/alias/implicit) and blocks that stop reading (alias coverage
follows the canonical occurrence).

### Executable output boundary

Rust owns Card IR schema 1 and validation; archive schemas are independent.
`mtg-sim catalog build-ir ARCHIVE --out DIR` publishes whole-archive bulk IR
([profiles and admission](game-engine-architecture.md#profiles-and-admission)).
Generated `packages/card-data/sets/` is never hand-edited or committed; engine
catalogs remain small reviewed source fixtures.

## Ingestion

Root ingestion scripts are independent of deck-builder's ingestion/DB.
`npm run ingest` fetches Scryfall's bulk manifest with descriptive `User-Agent`
and `Accept` headers, downloads `oracle_cards` to `.scryfall-cache/oracle-cards.json`
via temp file + atomic rename after full validation (reusing validated caches
<24 h; failures preserve the prior corpus). The reader handles gzip JSONL and
legacy JSON arrays without reserializing fields/numbers, rejecting invalid UTF-8,
truncated gzip or multi-record lines.

Validation and archives default to locked paper evidence (`paper-printing-evidence-non-silver-non-acorn-v2`:
requires an eligible non-silver, non-acorn paper printing per Oracle identity;
`digital` on a representative does not exclude, and no Un-set is bulk-excluded).
Token, double-faced token, emblem, art-series, planar, vanguard and scheme
layouts exclude separately; other unsupported cards fail (empty text valid;
missing/null face text fails). Rebuild locked paper evidence (refusing existing
outputs; missing evidence errors rather than shrinking the denominator):

```sh
sh scripts/engine-env.sh node scripts/build-paper-evidence.ts --locked NEW-evidence.json
```

## Development and verification

The [package manual](../packages/oracle-parser/AGENTS.md#focused-workflow) owns
setup and the gate. Run root corpus validation only when relevant (never
refreshes inputs):

```sh
sh scripts/engine-env.sh npm run validate
sh scripts/engine-env.sh npm run validate -- --json
```

Reports bind corpus, evidence, scope, Git revision and parser source hash
(`sourceIdentity()` in `scripts/validate-parser.ts`, including dirty edits; R7
generation includes the archive writer). Compare only matching corpus/scope and
review changed ASTs; falling coverage may fix false positives.
