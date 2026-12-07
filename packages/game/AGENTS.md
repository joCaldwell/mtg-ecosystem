# Game application

Kind: Agent rules.

Read root guidance and [client contracts](../../docs/game-client.md). Owns `web/`
(decision/session UI and harness), `server/` (launch/recovery, native/bot lifetime,
human-seat proxy) and `shared/` contracts; game-ui owns display and Rust owns
gameplay. Multiverse composes `/server` with deck-builder in one process (no second
login, DB or deployment); `@multiverse/game-client` preserves former browser exports.

Server code uses public deck-builder `./application` ports (Actor, SQL gate, account
checks, owned deck capture) — never private deck/auth SQL. Migrations and deletion
stop handoffs stay in deck-builder. Browser code never imports server modules.

## Public integration boundary

- `/session` exports `GameSession({gameId, bootstrapFile, headingLevel, interactive})`
  over a memory-only File and same-origin `/api/games/:id/native` (account cookies +
  human seat auth; reload needs a fresh grant). `/session-qualification` exports the
  pure profile/catalog/build fence.
- Harness fixture routes: `/`, `/fixtures/opening`, `/fixtures/missing-metadata`,
  `/fixtures/decisions`.

## Boundaries

- `hosted`: injected product HTTP/nav/UI ports; launch, saved records and live
  session stay separate so setup never loads the SDK.
- `app`: routes/lifetime; components never fetch or touch storage.
- `session`: SDK effects, auth, exclusive ownership and recovery; pure modules
  inject effects with no browser/React/SDK runtime deps.
- `decisions`: local drafts over supplied candidates/constraints and original
  context; never infer legality, costs, payment, combat or source meaning from text.
- `presentation`: permitted projections and producer-owned public metadata; no IR,
  snapshots, source fetching or private fixtures.
- `features`: public game-ui exports only; never duplicate table components or
  import deck-builder internals, SDK example policies or compiler internals.
- `fixtures`: checked-in qualified capture for harness routes (composed only by
  `app`), keeping exact producer facts/provenance; never invent card or decision data.

## Setup and checks

Install locked deps (`packages/deck-builder`, `game-ui`, `game-server/sdk`, `game`)
with pinned Node (`sh scripts/engine-env.sh`) and `--workspaces=false --ignore-scripts`,
then run:

```sh
sh scripts/engine-env.sh npm --prefix packages/game run check --workspaces=false
```

Commands build the SDK from its tracked schema when stale and verify
[`sdk-qualification.json`](sdk-qualification.json); never substitute historical
fixtures or invoke Cargo. Moving the SDK re-qualifies `sdk-qualification.json`,
schema identity and decision inventory in the same PR (`check:engine` runs
`node packages/game/scripts/check-sdk-qualification.mjs`).

Vite dev (open numeric `http://127.0.0.1:5173/join`, import one seat, then `/table`;
unconfigured Vite serves fixtures):

```sh
MTG_CLIENT_UPSTREAM=http://127.0.0.1:18741 \
sh scripts/engine-env.sh npm --prefix packages/game run dev --workspaces=false
```

`check` runs receipts, types, boundaries, pure tests and build; `test:browser`
serves fixtures on 4179; `test:tooling` covers `browser-checks/` tooling. Browser
tests (explicit Playwright install; live smoke needs an independently running
qualified host and four human-owned seats, no bots):

```sh
sh scripts/engine-env.sh node packages/game/node_modules/@playwright/test/cli.js install chromium firefox
sh scripts/engine-env.sh npm --prefix packages/game run test:browser --workspaces=false
MTG_CLIENT_LIVE_ORIGIN=http://127.0.0.1:18741 \
MTG_CLIENT_SEAT_FILES=/private/seat-0.json,/private/seat-1.json,/private/seat-2.json,/private/seat-3.json \
sh scripts/engine-env.sh npm --prefix packages/game run test:browser:live --workspaces=false
```

Keep [authorization](../../docs/game-client.md#authorization-reads-and-ownership),
[command journal](../../docs/game-client.md#durable-command-journal),
[qualification](../../docs/game-client.md#qualification), keyboard focus, reduced
motion, text fallbacks and remote-update focus ownership intact.
