# Oracle text parser

Kind: Contract.

## Pipeline and public API

- `ok: true` means printed text was consumed into typed AST nodes, not certified for rules execution.
- Lexing never drops characters.

## Data contracts

- Scryfall printing `id` is distinct from `oracle_id`.
- Null Oracle text is distinct from an empty string.
- `packages/card-data/sets/` is generated output; never hand-edit or commit it.

### AST archive

- Archive manifests declare `executable: false`.
- In-scope rows carry `printedSha256` over exact serialized printed evidence.

## Ingestion

```sh
sh scripts/engine-env.sh npm run ingest
sh scripts/engine-env.sh node scripts/build-paper-evidence.ts --locked NEW-evidence.json
python3 scripts/check-printed-regressions.py BASELINE CANDIDATE PREVIOUS
sh scripts/engine-env.sh npm run validate
```
