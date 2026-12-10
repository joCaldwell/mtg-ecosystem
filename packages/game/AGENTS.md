# Game application

Kind: Agent rules.

Read [game-client.md](../../docs/game-client.md) before editing.

- Server code consumes deck-builder's public `./application` ports only; never query deck or auth tables directly.
- Moving the native build re-qualifies [`sdk-qualification.json`](sdk-qualification.json) and the decision inventory in the same PR; schema hashes are derived, never stored ([SDK manual](../game-server/sdk/AGENTS.md)).

## Setup and checks

Install locked dependencies with `--workspaces=false --ignore-scripts`, then run:

```sh
sh scripts/engine-env.sh npm --prefix packages/game run check --workspaces=false
```

Never invoke Cargo from game package scripts.
