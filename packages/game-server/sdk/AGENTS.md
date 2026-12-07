# Game protocol TypeScript SDK

Kind: Agent rules.

Rust DTOs own protocol shapes; never write handwritten replacements. Capabilities stay only in private fields and `Authorization` headers (never URLs, errors or logs).

## Build, verify and re-pin

```sh
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run build --workspaces=false
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run verify --workspaces=false
```

Moving an export or SDK source re-pins in the same commit. Resolve SDK merge conflicts by regenerating:

1. `git rm -r --cached --ignore-unmatch packages/game-server/sdk/{dist,generated}`
2. `sh scripts/engine-env.sh cargo build -p mtg-server`, then
   `node packages/game-server/sdk/scripts/refresh-schema.mjs`
3. `node packages/game-server/sdk/scripts/build.mjs --force`
4. Update `protocol_schema_sha256`, `bootstrap_schema_sha256` and
   `sdk_build_manifest_sha256` (sha256 of `dist/build.json`) in
   `packages/game/sdk-qualification.json`, then run
   `node packages/game/scripts/prepare-fixtures.mjs` for `sdk-identity.ts`.
