# Game protocol TypeScript SDK

Kind: Agent rules.

Read the [server manual](../AGENTS.md) and [hosting contract](../../../docs/game-engine-server.md)
(limits, cursors, routes). Rust public DTOs and [`protocol::ROUTES`](../src/protocol.rs)
own wire schemas, methods and paths; [`src/client.ts`](src/client.ts) owns
exported types and methods—never handwrite observations, responses, tuples,
quantities or counters. Root and `/browser` export production ESM/declarations
from `dist/`, never source/examples; Node-only `./presentation-producer` checks
pinned source identities against [`presentation.schema.json`](../tools/presentation.schema.json).

## Constraints and transport contract

- This nested package owns its lock and local `node_modules` outside root
  workspaces. Use pinned Node with `--workspaces=false --ignore-scripts`; never
  replace root dependencies, start Cargo or edit Rust from SDK commands.
- Never track `dist/` or `generated/`, restore runtime validator compilation,
  `unsafe-eval` or implicit browser downloads.
- Capabilities stay in private fields and `Authorization` headers—never URLs,
  errors or JSON logs. Keep raw JSON/schema validation, exact numeric/cursor/body
  bounds, early stream cancellation and response correlation.
- `fetch` omits credentials, rejects redirects and never retries commands
  implicitly. The SDK has no persistence, journal, retry policy, policy inference
  or fabricated actions; [client contracts](../../../docs/game-client.md#durable-command-journal)
  own journaling, presentation, [decision candidates](../../../docs/game-client.md#core-action-discovery)
  and [qualification](../../../docs/game-client.md#qualification).
- Protocol validation is not gameplay legality or seat authorization. Payment
  advice binds the current revision and decision token; abort on change, and
  submit confirmed actions as ordinary commands.
- Mock/schema success does not qualify real hosting, durable recovery or
  four-player integration; saved-state compatibility requires native build and
  catalog provenance, not schema hashes.

## Build, verify and re-pin

From repo root (pinned Node, no Rust):

```sh
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk ci --workspaces=false --ignore-scripts
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run build --workspaces=false
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run verify --workspaces=false
```

`schema/` tracks exact `mtg-server schema`/`bootstrap-schema` output (a host test
catches drift). `build` writes ignored `generated/` (declarations, routes,
standalone Ajv validators) and `dist/` with digest pins (`generation.json`,
`build.json`) when stale; `verify` runs strict typecheck/tests and writes
receipts under `generated/`.

Moving an export or SDK source re-pins in the same commit. Resolve SDK merge
conflicts by regenerating (never taking either side of a pin):

1. `git rm -r --cached --ignore-unmatch packages/game-server/sdk/{dist,generated}`
2. `sh scripts/engine-env.sh cargo build -p mtg-server`, then
   `node packages/game-server/sdk/scripts/refresh-schema.mjs`
3. `node packages/game-server/sdk/scripts/build.mjs --force`
4. Update `protocol_schema_sha256`, `bootstrap_schema_sha256` and
   `sdk_build_manifest_sha256` (sha256 of `dist/build.json`) in
   `packages/game/sdk-qualification.json`, then run
   `node packages/game/scripts/prepare-fixtures.mjs` for `sdk-identity.ts`.

## Browser proofs

Install locked browsers separately, then run the synthetic loopback CSP proof
(writes create-new receipts under `generated/`; proves no Rust hosting or seat
isolation):

```sh
sh scripts/engine-env.sh node packages/game-server/sdk/node_modules/playwright/cli.js install chromium firefox
sh scripts/engine-env.sh npm --prefix packages/game-server/sdk run test:browser --workspaces=false
```

Read-only real-host proof requires an independently running compatible host at
opening and individual private seat files (never registry files). It uses picker
import and an allowlisted same-origin proxy, sends no commands, prints no
credentials/observations, writes scrubbed receipts under `generated/`, and makes
no completed-game or crash-recovery claim:

```sh
SDK_NATIVE_COMMIT=<full-source-SHA> SDK_NATIVE_INFO=/absolute/native-info.json \
SDK_NATIVE_BIN=/absolute/mtg-server SDK_BROWSER_HOST_ORIGIN=http://127.0.0.1:18741 \
sh scripts/engine-env.sh node packages/game-server/sdk/scripts/test-browser-host.mjs /private/seat0.json /private/seat1.json
```

## Finite completion consumers

Run one process per seat with bounded private stdin `{baseURL, matchId, capability, viewer, outputPath?}`
(viewer 0–3; never capability argv/env/logs; optional output is create-new `0600`;
scrubbed stdout):

```sh
sh scripts/engine-env.sh node packages/game-server/sdk/src/examples/foundations-consumer.mjs < /private/seat-0-bootstrap.json
```

Finite completion examples (not bots or browser controls):
- `foundations-consumer.mjs`: keep/pass, empty combat, offered discard and
  mandatory Commander returns (natural decking witness; no lands/casts/activations).
- `commander-consumer.mjs`: admitted all-Isamaru pod land/commander/payment/attack
  sequence (no optional hand spells).

Unsupported requests stop. The retry loop resends the original envelope/ID only on
unknown transport outcomes and 429/503 (max 24 attempts, 8 min/op, 25 min overall,
5,000 accepted inputs/seat, 20,000 total). Stale revision stops rather than
minting a new ID; accepted counts are acknowledgments, not resolution; no
crash-resume guarantee; resource/deadline/input stops are not rules outcomes.
Four-client proofs keep separate [host qualification](../../../docs/game-engine-server.md#hosted-profiles).
