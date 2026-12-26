# Oracle parser

Kind: Agent rules.

Read the [contract](../../docs/oracle_parser.md) and [work rules](../../docs/game-engine-development.md#work-rules) before editing.

## Design rules and development loop

Never refresh frozen corpora for acceptance gains. Fix false positives first. Pair each new wording with its nearest wrong wording in the matching `test/grammar-*.test.ts` table. Add rows only.

`oracle-ast/build.rs` regenerates Rust AST modules on build from `src/ast.ts`. Refresh any changed fixture cards with `node scripts/refresh-card-fixtures.ts`, and check with:

```sh
sh scripts/engine-env.sh npm --prefix packages/oracle-parser run check --workspaces=false
```
