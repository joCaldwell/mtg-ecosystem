# Oracle parser

Kind: Agent rules.

Read root [AGENTS.md](../../AGENTS.md) and the [parser contract](../../docs/oracle_parser.md)
(AST, printed evidence, archive, ingestion). Root scripts own ingestion/archive
tooling. Prioritize general grammar/AST work per the
[foundation systems](../../docs/game-engine-rework.md#foundation-systems) and
[grammar work rule](../../docs/game-engine-rework.md#work-rules), folding
wording-specific variants into general shapes.

## Constraints

- Parse complete supported syntax into typed nodes or fail; no lossy raw-text
  fallback, dropped keywords/characters, `any` AST or compatibility shims.
- Keep [tracked normalization](../../docs/oracle_parser.md#pipeline-and-public-api)
  byte-identical to ordinary normalization and preserve the
  [line/modal invariants](../../docs/oracle_parser.md#responsibilities-and-invariants);
  every `null` result restores cursor and effect context.
- `src/ast.ts` owns AST shapes; `parser/keywords.ts` owns accepted keywords (no
  parallel inventories). Changing `ast.ts` requires `node scripts/generate-rust-ast.ts`.
- Preserve symbolic references and target provenance for Rust to resolve.
- Keep corpora, snapshots and generated outputs ignored; never refresh a frozen
  corpus to improve percentages. The [R7 writer](../../docs/oracle_parser.md#ast-archive)
  verifies against the registered predecessor and writes a fresh path.

## Focused workflow

Run pinned Node via `sh scripts/engine-env.sh` from repo root (bootstrap only if
missing/broken per [fresh worktree](../../docs/game-engine-development.md#fresh-worktree)).
No root `npm install`, implicit toolchain download, Java or emitted build step;
Node runs explicit `.ts` imports with erasable syntax only. Gate (offline, types
plus structural/negative tests):

```sh
sh scripts/engine-env.sh npm --prefix packages/oracle-parser run check --workspaces=false
```

Fix false positives before expanding grammar, add paired positive/negative
structural tests, then run the gate. Run [corpus validation](../../docs/oracle_parser.md#development-and-verification)
only when needed with matching corpus/scope/source hashes; acceptance may fall
when correctness improves and never establishes execution support.
