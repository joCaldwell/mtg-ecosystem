# Oracle parser

Kind: Agent rules.

Read the root manual and [parser guide](../../docs/oracle_parser.md), which owns
AST, printed evidence, archive and ingestion contracts. This package owns the TypeScript
syntax AST and printed evidence. Root scripts own ingestion/archive
tooling. Rust owns semantic analysis, lowering and executable IR
([system ownership](../../README.md#system-architecture),
[engine architecture](../../docs/game-engine-architecture.md)). Grammar and AST
work is general, prioritized by concept generality in the
[foundation plan](../../docs/game-engine-rework.md#foundation-systems), and
folds wording-specific AST variants into general shapes. Parse-only or
AST-generality work is welcome when each new shape reaches a typed Rust
lowering or a located Rust rejection. Cuts follow the
[archive contract](../../docs/oracle_parser.md#ast-archive) until the
[cut follow-up](../../docs/game-engine-rework.md#archive-cuts-and-certification) lands.

## Constraints

- Compile complete supported syntax into typed nodes or fail; no lossy raw-text
  fallback, dropped keywords/characters or `any` AST. Wrong success is worse than
  rejection. Prefer a clear experimental AST change over compatibility shims.
- Keep [tracked normalization](../../docs/oracle_parser.md#pipeline-and-public-api) byte-identical to ordinary normalization.
- Preserve the guide's [line and modal invariants](../../docs/oracle_parser.md#responsibilities-and-invariants);
  every `null` parser result restores cursor and effect context. Keep complete
  source and explicit diagnostics.
- `src/ast.ts` owns shapes; `parser/keywords.ts` owns accepted keyword vocabulary.
  Do not write parallel module/type inventories.
- Parsing establishes grammar acceptance. Use exact source data and cited rules,
  preserve symbolic references and target provenance, and let Rust resolve them.
  Changing `ast.ts` requires `node scripts/generate-rust-ast.ts`.
- Downloaded corpora, raw snapshots and generated archives/reports stay ignored
  and protected. Never refresh a frozen corpus to improve a comparison percentage.
  The [R7 writer](../../docs/oracle_parser.md#ast-archive) verifies against the
  pinned R6 baseline and publishes to a fresh path.

## Focused workflow

Use pinned Node through `sh scripts/engine-env.sh` from repository root. Reuse
healthy dependencies; missing/broken installs use the
[conditional bootstrap](../../docs/game-engine-development.md#fresh-worktree).
No root `npm install`, implicit toolchain download, Java or emitted build step.
Node executes explicit `.ts` imports with erasable syntax only. The gate runs
TypeScript plus structural/negative Node tests, with no network or bulk cache:

```sh
sh scripts/engine-env.sh npm --prefix packages/oracle-parser run check --workspaces=false
```

Fix false positives before expanding grammar: read complete source/rules, extend
AST/parser or reject, add structural positives with paired negatives, then run
the gate. Run [corpus comparison](../../docs/oracle_parser.md#development-and-verification)
only when needed, with matching corpus/scope/source hashes; acceptance may fall
when correctness improves, and percentages never establish execution support.
