# Oracle parser

Kind: Agent rules.

Read [oracle_parser.md](../../docs/oracle_parser.md) and [work rules](../../docs/game-engine-rework.md#work-rules) before editing.

## Design rules and development loop

- Parse complete supported syntax into typed AST nodes or fail explicitly; never fall back to raw text or drop characters.
- `src/ast.ts` owns AST shapes; any edit to `src/ast.ts` requires running `node scripts/generate-rust-ast.ts`.
- Never refresh a frozen corpus to improve acceptance percentages.
- Fix false positives before expanding grammar. Add a new wording, and its nearest wrong wording, as rows in the matching `test/grammar-*.test.ts` table, not new tests; then run:

```sh
sh scripts/engine-env.sh npm --prefix packages/oracle-parser run check --workspaces=false
```
