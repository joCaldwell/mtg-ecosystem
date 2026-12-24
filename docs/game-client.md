# Game client contracts

Kind: Contract.

## Scope

Browser client contract for authorized game sessions, command journaling and native asset delivery over the host SDK.

## Package, privacy and presentation boundaries

- Observed characteristics win over static metadata; never apply heuristics or turn-time external fetches.
- Card images load only through the own-origin image route.
- No service worker, no private cache, no URL secrets and no telemetry of private observations.
- Archived replays of completed games are stored only on the product server (`game_replays`, owner/UI-only `no-store` routes, bounded compressed/expanded sizes, own-origin art paths only, never in browser caches); they are read-only viewer recordings and never confer a seat or rules outcome.

## Authorization, reads and ownership

- Bootstrap identity must match the host's pinned build and catalog identity.
- Seat capabilities live in memory only (discarded on unmount or reload).
- Acquire the exclusive Web Lock before every session network or journal operation.
- Cap `Retry-After` cooldowns at ≤60 s.

## Durable command journal

- IndexedDB database `multiverse-command-journal`, store `commands`, keyed by `[origin, match, seat]`.
- Write each command record beside its send, never ahead of it; a failed write does not block play.
- One move is one host round trip: the open long poll brings the new view, and an accepted decision counts as consumed once a read passes its expected revision without offering its token. Ask the host for execution status only for a recovered record or an accepted one no read has settled.
- Cap unresolved records at ≤64 entries.

## Core action discovery

- Enforce only host-supplied counts and constraints; never infer legality from card text.
- The host's autopilot (`autopilot.rs`) alone decides every automatic pass and empty declaration from the seat's stops, yields, Always pass rules and Full control. The client sends those settings, reads the host's per-seat status, and asks it to answer only the decision token that status judged. It asks again, by a yield the player holds, at an object that was on the stack with the same targets when they chose it. Priority with unspent mana passes only when asked, after the client's floating-mana warning. A stop the player adds goes to the host at once; one they take away goes once the presses pause, or before their next command. Both govern later steps only: a decision open when they change stays the player's until answered (Always pass rules and ability mutes still apply at once).
- On an auto-pay mismatch, hand payment selection back to the player.

## Native delivery and operator procedure

`serve-client` requires numeric loopback, exact `Host`, absent or matching `Origin` and restrictive CSP (`nosniff`, `no-referrer`, frame denial).

Provision from the repo root with actual filenames and digests, a fresh `0700` private registry parent and `0600` seat files. Append the asset paths from [pool-symbols.json](../packages/game-server/tools/pool-symbols.json) to the `export-client.ts` file list.

```sh
sh scripts/engine-env.sh node packages/game-server/tools/client-artifacts.ts \
  packages/game-engine/tests/fixtures/expected-match-ir.json \
  /absolute/protocol.schema.json /absolute/new-presentation
sh scripts/engine-env.sh node packages/game-server/tools/export-client.ts \
  /absolute/client/dist /absolute/new-public-bundle \
  index.html assets/EXACT.js assets/EXACT.css
/absolute/provision_client /absolute/NEW_REGISTRY /absolute/NEW_PRIVATE_EXPORT_DIR http://127.0.0.1:18741
/absolute/mtg-server serve-client /absolute/NEW_REGISTRY 127.0.0.1:18741 \
  /absolute/new-public-bundle BUNDLE_SHA256 \
  /absolute/new-presentation ARTIFACT_MANIFEST_SHA256
```

## Qualification

[`sdk-qualification.json`](../packages/game/sdk-qualification.json) pins the qualified native build and catalog (schema hashes are derived); [packages/game/AGENTS.md](../packages/game/AGENTS.md#setup-and-checks) owns verification commands.
