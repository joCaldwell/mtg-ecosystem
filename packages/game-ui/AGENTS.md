# Shared game presentation

Kind: Agent rules.

This package is the public display boundary used by the unified product and the
standalone game-client harness. Read the root manual before editing.

- Own the shared play table ([plan](../../docs/play-table.md)): seats, zones,
  cards, counters, inspection, the action row (`TableActions`) and the top bar's chrome (`TableBar`
  slots, step track, primary button, icon buttons, `TableMenu`); hosts supply
  every label, step, item and the way back. Inputs must already be authorized
  observations or qualified fixtures; gestures act through the host's
  affordance adapter, which alone says what is legal or editable.
- No gameplay wire definitions, SDK, session/controller, account, routing, I/O,
  compiler/IR, source fetching or application-private dependencies.
- Never compute legality or infer facts from printed card text. Unknown values
  remain explicit. Preserve exact handle selection and keyboard focus return.
- CSS Modules and `--game-*` tokens are scoped to `GameSurface`/component roots.
  No `:root`, body or document styles. React is a peer; hosts deduplicate it.
- Only public package exports may be consumed from outside. Fixtures belong to the
  consumer, never this package.
- Run `npm --prefix packages/game-ui run check --workspaces=false` with pinned
  Node through `scripts/engine-env.sh`; integration browser checks belong to the
  consumer. Do not start Cargo or regenerate SDK artifacts.
