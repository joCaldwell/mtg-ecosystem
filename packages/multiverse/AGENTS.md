# Multiverse product application

Kind: Agent rules.

This package owns the product UI, frontend build and process composition; read the
root manual, [architecture](web/ARCHITECTURE.md) and [design](web/DESIGN.md) before
editing browser code. [Application boundaries](web/ARCHITECTURE.md#application-boundaries)
own public backend/game dependencies and [game launch](web/ARCHITECTURE.md#game-launch)
its gates. `../game` owns game implementation behind public exports; backend identity
and data stay in deck-builder behind `./host` and `./contracts`.

- Reuse the existing Actor/account system, storage paths, `DECKBUILDER_*` settings,
  credentials, MCP and public URLs. Browser requests go only through `web/src/api`.
- No private cross-package imports, copied display, inferred legality or card facts.
- Keep lazy loading, native modal containment, IME safety, text scaling, route
  focus and responsive access; preserve drafts and selection across remote updates,
  inspection and resizing.

## Local setup

From repository root, with pinned Node (`sh scripts/engine-env.sh`) and
`--workspaces=false --ignore-scripts`: `npm ci` in `packages/deck-builder`,
`packages/game-ui`, `packages/game` and `packages/multiverse`, then:

```sh
sh scripts/engine-env.sh npm --prefix packages/multiverse run dev --workspaces=false
```

Backend launch commands delegate to the product manager, keeping backend `.dev`
lease/log and storage defaults. Use explicit disposable DB/DATA paths for tests.
No product command starts Cargo or exports/needs native or SDK artifacts.

## Native admission configuration

Opt-in and does not itself enable games. Supply all five settings from independently
qualified native artifacts (never guessed): `MULTIVERSE_NATIVE_EXECUTABLE` (absolute
path), `MULTIVERSE_NATIVE_CATALOG_SHA256`, `MULTIVERSE_NATIVE_PROFILE`,
`MULTIVERSE_NATIVE_ENGINE_BUILD_ID` and `MULTIVERSE_NATIVE_SERVER_BUILD_ID`. Partial
config refuses startup; absent config reports unavailable. The adapter calls
`mtg-server admit-client`
([contract](../../docs/game-engine-server.md#read-only-product-admission)) without
a shell, app credentials or arbitrary native commands; native rejection stays
distinct from process failure and stale deck revision.

The lifecycle bridge also requires `MULTIVERSE_NATIVE_LIFECYCLE_DIRECTORY` (absolute
private 0700 dir) and `MULTIVERSE_NATIVE_HUMAN_ORIGIN` (exact numeric loopback HTTP
origin); `mtg-server lifecycle-profile commander-foundations-v1` reports pins.
Retain the executable and directory. The bridge caps at two concurrent games, each
with one offline registry/server and three seat consumers
([lifecycle](../../docs/game-engine-server.md#product-native-lifecycle)). Start game
requires the approved foundations release and native deck admission; shared
registries, remote HTTPS bootstrap, automated attachments and whole-profile play
are out of scope.

## Verification

Run product `check` (server/browser types and tests), `build:web`, then
`node scripts/check-public-bundle.mjs` from this package (initial public JS under
110,000 gzip bytes). Capability/identity changes also run the
[backend gate](../deck-builder/AGENTS.md#focused-test-gate); display and session
changes run their package checks. Browser checks use
[disposable actor-scoped fixtures](../deck-builder/AGENTS.md#browser-regressions),
never hosted/owner data; [client qualification](../../docs/game-client.md#qualification)
binds source-qualified acceptance.
