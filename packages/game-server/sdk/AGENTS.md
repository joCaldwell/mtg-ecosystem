# Game protocol TypeScript SDK

Kind: Agent rules.

Rust DTOs own protocol shapes; never hand-write replacements. Keep capabilities in private fields and `Authorization` headers only (never URLs, errors or logs).

## Build, verify and refresh

```sh
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run build --workspaces=false
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run verify --workspaces=false
```

Refresh `schema/` in the same commit as Rust wire changes. Never store a schema hash: derive via `schemaSha256` (`scripts/protocol-schema.mjs`); SDK exports `PROTOCOL_SCHEMA_SHA256`. After merging `main` into a wire branch, regenerate and stage snapshot and wire shape files:

```sh
npm run engine:regen
```
