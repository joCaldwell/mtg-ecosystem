# Shared game presentation

Kind: Agent rules.

Public display boundary for the unified product and standalone game-client harness.
Read the root manual before editing.

- Own the shared play table ([plan](../../docs/play-table.md)): seats, zones, cards,
  counters, inspection, `TableActions` and top-bar chrome (`TableBar`, step track,
  primary button, icon buttons, `TableMenu`); hosts supply labels, steps, items and
  navigation. Inputs are authorized observations or qualified fixtures; gestures go
  through the host's affordance adapter, which alone defines legality/editability.
- No wire definitions, SDK, session/controller, account, routing, I/O, compiler/IR,
  source fetching or private app imports.
- Never compute legality or infer facts from card text; keep unknown values explicit
  and preserve exact handle selection and keyboard focus return.
- Scope CSS Modules and `--game-*` tokens to `GameSurface`/component roots (no
  `:root`, `body` or document styles). React is a peer deduplicated by hosts.
- Consume only public exports; fixtures live in consumers, never here.
- Verify with `sh scripts/engine-env.sh npm --prefix packages/game-ui run check --workspaces=false`.
  Integration browser checks live in consumers; never invoke Cargo or regenerate SDKs.
