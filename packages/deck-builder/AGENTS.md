# Deck-builder backend

Kind: Agent rules.

Read [deck-builder-contract.md](../../docs/deck-builder-contract.md) and [OPERATIONS.md](OPERATIONS.md) before editing.

- Pass an explicit verified `Actor` below both HTTP and MCP; enforce tenant, owner and `via` checks inside shared services with no default tenant actor.
- Route all deck membership mutations through `applyChanges`.
- Inspect a real MCP transcript after consequential tool-description or rendered-text changes.
- Never run tests against owner or live hosted data, and never copy a bare live database.

Check from repo root:

```sh
sh scripts/engine-env.sh npm --prefix packages/deck-builder run check --workspaces=false
```

Rebuild the browser-check seeds from the locked inputs after any schema change (`browser-checks/serve.ts` refuses a seed at another schema):

```sh
sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts
```
