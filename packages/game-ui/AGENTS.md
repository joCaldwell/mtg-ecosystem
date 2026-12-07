# Shared game presentation

Kind: Agent rules.

Read [play-table.md](../../docs/play-table.md) before editing.

- Hosts supply legality, labels and gesture meaning via the affordance adapter; never infer legality from card text.
- No I/O, SDK, routing, account state or private app imports.
- Scope CSS Modules and `--game-*` tokens to `GameSurface` and component roots (no `:root` or document styles).

Check from repo root:

```sh
sh scripts/engine-env.sh npm --prefix packages/game-ui run check --workspaces=false
```
