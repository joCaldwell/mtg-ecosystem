# Game application

Kind: Agent rules.

Read [game-client.md](../../docs/game-client.md) before editing.

- Server code consumes deck-builder's public `./application` ports only; never query deck or auth tables directly.
- Moving the SDK re-qualifies [`sdk-qualification.json`](sdk-qualification.json), schema identity and decision inventory in the same PR.

## Setup and checks

Install locked dependencies with `--workspaces=false --ignore-scripts`, then run:

```sh
sh scripts/engine-env.sh npm --prefix packages/game run check --workspaces=false
```

Never invoke Cargo from game package scripts.
