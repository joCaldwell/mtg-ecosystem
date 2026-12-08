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

The browser-check seeds are named by the card data, all of `src/`, `package-lock.json`, the seed builders and their deck lists (`browser-checks/lib/paths.mjs`); after any change there, the suite finds no seed and names the build command. `browser-checks/serve.ts` still refuses a seed at another schema. Build them from the locked inputs:

```sh
sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts
```
