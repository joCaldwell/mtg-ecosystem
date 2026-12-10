# Game protocol TypeScript SDK

Kind: Agent rules.

Rust DTOs own protocol shapes; never write handwritten replacements. Capabilities stay only in private fields and `Authorization` headers (never URLs, errors or logs).

## Build, verify and refresh

```sh
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run build --workspaces=false
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run verify --workspaces=false
```

Moving an export refreshes `schema/` in the same commit. Nothing else stores a schema hash: every consumer, the site image and `scripts/server-release.mjs` included, derives it with `schemaSha256` (`scripts/protocol-schema.mjs`), and the SDK exports it as `PROTOCOL_SCHEMA_SHA256`. After merging main into a wire branch, the snapshot is the only conflict; settle it by regenerating, then `git add` the snapshot:

```sh
sh scripts/engine-env.sh cargo build -p mtg-server && node packages/game-server/sdk/scripts/refresh-schema.mjs
```
