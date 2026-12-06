# Generated protocol SDK

Kind: Agent rules.

Read the [parent server manual](../AGENTS.md) and [README](README.md), which owns
build, verification and browser-proof commands. Rust public DTOs/protocol own wire
definitions; never handwrite observations, responses, tuples, quantities or
counters. Mock/schema success does not qualify real hosting, durable recovery or
admitted four-player integration.

This nested package owns its exact lock and real local node_modules outside root
workspaces. Use pinned Node and `--workspaces=false --ignore-scripts` installs;
never replace shared root dependencies. SDK commands never start Cargo or change
Rust. Never track `dist/` or `generated/`, restore runtime validator compilation,
unsafe-eval or implicit browser downloads.

Moving an export or SDK source re-pins in the same commit. Resolve SDK merge
conflicts this way, never taking either side of a pin:

1. `git rm -r --cached --ignore-unmatch packages/game-server/sdk/{dist,generated}`
2. `sh scripts/engine-env.sh cargo build -p mtg-server`, then
   `node packages/game-server/sdk/scripts/refresh-schema.mjs`
3. `node packages/game-server/sdk/scripts/build.mjs --force`
4. set `protocol_schema_sha256`, `bootstrap_schema_sha256` and
   `sdk_build_manifest_sha256` (sha256 of `dist/build.json`) in
   `packages/game/sdk-qualification.json`, then run
   `node packages/game/scripts/prepare-fixtures.mjs` for `sdk-identity.ts`.

Capabilities stay in private fields/Authorization, never URLs/errors/JSON logs.
Keep raw JSON/schema validation, exact numeric/cursor/body bounds, early stream
cancellation and response correlation. Fetch omits credentials, rejects redirects
and never retries commands implicitly; no persistence, journal, retry policy,
policy inference or fabricated actions. A saved-state compatibility claim requires
actual native build/catalog provenance, not matching schema hashes.
