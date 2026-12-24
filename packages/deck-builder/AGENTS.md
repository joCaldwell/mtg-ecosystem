# Deck-builder backend

Kind: Agent rules.

Read [deck-builder-contract.md](../../docs/deck-builder-contract.md) and [OPERATIONS.md](OPERATIONS.md) first.

- Pass an explicit verified `Actor` below HTTP/MCP; enforce tenant, owner and `via` checks in shared services (no default tenant actor).
- Route all deck membership mutations through `applyChanges`.
- Inspect a real MCP transcript after consequential tool-description or rendered-text changes.
- Never test against owner/live data or copy a bare live DB.

```sh
sh scripts/engine-env.sh npm --prefix packages/deck-builder run check --workspaces=false
```

Rebuild browser-check seeds after changing `src/`, lockfile, seed builders or fixtures (`browser-checks/lib/paths.mjs`):

```sh
sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts
```
