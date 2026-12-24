# Oracle text parser

Kind: Contract.

## Pipeline and public API

Consume all printed syntax into typed AST nodes or fail at a location. Never drop characters or fall back to raw text. `ok` certifies syntax alone. Renaming or moving parser functions can change `unparsed:<construct>` in the next cut’s `blockers.tsv`.

## Data contracts

Distinguish Scryfall printing `id` from `oracle_id` and null Oracle text from empty text. Never edit or commit generated `packages/card-data/sets/`.

### AST archive

Parse one pinned Scryfall source with the current parser. Mark the archive `executable: false`. Hash each in-scope row’s exact serialized printed evidence as `printedSha256`.

## Ingestion

```sh
sh scripts/engine-env.sh npm run ingest
sh scripts/engine-env.sh node scripts/build-paper-evidence.ts --locked NEW-evidence.json
python3 scripts/check-printed-regressions.py BASELINE CANDIDATE PREVIOUS
sh scripts/engine-env.sh npm run validate
```
