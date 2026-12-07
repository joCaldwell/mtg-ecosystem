# Frontend architecture

Kind: Architecture.

React app in `packages/multiverse`; paths below are relative to `web/src`.
[DESIGN.md](DESIGN.md) owns visuals/interaction; [AGENTS.md](../AGENTS.md) owns
setup/checks.

## Application boundaries

The [root package table](../../../AGENTS.md) assigns ownership; Rust host/core owns
catalog admission, rules, visibility, durable execution and outcomes. Multiverse
consumes deck-builder's `./host`, type-only `./contracts` and `./playtest` reducer;
game code consumes `./application` ports (Actor, reentrant SQL reservation, account
checks, owned deck capture). No private cross-package imports, second identity
system or storage migration. Preserve `DECKBUILDER_*` settings, data defaults,
credentials, MCP and shared URL formats; deck-builder keeps its independent DB and
release behavior.

Live and solo tables share `@multiverse/game-ui`, router-free and effect-free over
permitted view models ([manual](../../game-ui/AGENTS.md)); hosts supply gesture
meaning via an affordance adapter ([play table plan](../../../docs/play-table.md)).

## Layers

| Layer | Owns | May import |
| --- | --- | --- |
| `design` | Tokens and document styles | — |
| `ui` | Generic controls | Design CSS variables |
| `mtg` | Card presentation | `ui`, `domain`, public game-ui |
| `domain` | Pure transformations, no React/DOM | Type-only wire types from `api/client.ts` |
| `api` | Typed HTTP, queries and change stream | API modules; type-only public backend/game contracts |
| `features/x` | A screen or shared workflow | `ui`, `mtg`, `domain`, `api`, app hooks; other features via `index.ts` only |
| `app` | Routes, shells, providers and lifetime | All layers |

`test/web-architecture.test.ts` enforces boundaries. Feature barrels only re-export;
components never fetch or hardcode card facts. One component + CSS Module per file;
context only for distant consumers. New pages need feature, typed route, `SignedIn`
composition, server `src/page-paths.ts` allowlist entry and sidebar/phone decision.

## Data flow and recovery

- `useQuery`/`useLive` read server truth over principal-scoped SSE (reconnects or
  unknown changes invalidate all queries; others invalidate matching ones).
- `DeckStore` owns the authoritative composite replaced on mutation (browser never
  merges receipts or computes membership, checks, deltas or prices). Sessions key
  by deck ID, reject older membership/edit versions, fence pre-command reads and
  old mounted generations, and refresh equal-version metadata.
- `DeckUi` keeps drafts, selection and review cursor across inspection, filters,
  remote refresh and resize; remote updates announce without stealing focus.
- `ApiError` preserves status/text: hosted 401 → sign-in, 429 → retry time,
  404/403 → clear access, network/5xx refresh keeps loaded editor with Retry,
  render errors offer Reload.
- Domain commands use stable retry keys; refresh replayed composites before apply.
  Late reads/commands/searches/public responses cannot replace another deck, query
  or generation. Card-cache errors evict only their promise; live invalidation and
  price-source changes clear cached facts.
- Activity pages by 100-row `before_id`; Memories by `before_id` + `before_revised_at`
  (filter before paginate) with server scopes/budgets. Reset cursors on filter
  change and follow `has_more` for all open-deck memories.

## Routing and identity

`app/routes.ts` owns routing (normal links; router intercepts eligible same-origin
nav). Hash-era bookmarks rewrite once; unknown paths and unreadable shared pages 404.

Home `/` lists account decks. Play setup's optional owned deck carries real
revision/commander data (stale selections stay explicit); retired `/play/preview`
opens Play setup with `?deck=`. Never infer recent views, active games or results
from IDs, revisions or dates.

`SessionProvider` wraps private live/inbox/focus providers (local: user 1, no legal
routes; hosted: cookie sessions). No private query/SSE starts before auth;
legal/shared pages stay public; sign-out unmounts private providers; consent keeps
signed-query server authority.

Shared pages use `CardProviders` (no private providers) and `ReadOnlyDeck` with
`fromPublic` or owner-phone models and `DeckListProvider readOnly`, never a private
composite. Attribution uses `author_via`; pricing follows spec §4.4. Settings keeps
once-shown secrets in mounted state only, excludes them from export, requires typed
handle confirmation for account deletion and resets draft store to Lowest on
currency change. Admin UI never replaces server authorization.

## Responsive composition and navigation

CSS breakpoints: `PHONE_MAX_WIDTH=719`, `DRAWER_BREAKPOINT=960`,
`PANEL_BREAKPOINT=1100`. `PANEL_QUERY` selects navigation: **720–1099px uses tablet
nav** (960 bounds other layouts only), `<720px` uses `PhoneApp`, desktop panes
start at `1100px`. Phone runs Home, Play setup, library, read-only owned decks and
Inbox inside private providers; other screens explain the larger-screen requirement.

Below 1100px shells call `useWindowScroll`; desktop pins document and scrolls panes
(verify real wheel/touch, not `scrollTo`). `AppShell` keeps `<main>` mounted for
lazy suspension. `DeckBody` portals one panel into the side pane or a tablet sheet
opened only by card/header/tab/Deck details actions.

`sidebar_collapsed` applies at 1100px+ only, defaults expanded and keeps its saved
value on failure; tablet drawers stay expanded. >8 decks enables nav search in
expanded desktop nav only; active-deck reveal scrolls only nav. Agent footer reads
`/api/agents` (reads included); `has_agent_activity` stays write-based (spec §11.3).
Focus uses server-confirmed tab tokens, visible heartbeat and compare-and-clear.

## Loading, media and focus

Signed-in screens, phone composition, shared pages and game surfaces load lazily;
auth, shared actions, inspection and public compare/export load on request.

Navigation updates title and focuses rendered h1 once after lazy/data load (drafts,
filters and remote refresh never refocus). Images use stored Scryfall URLs with
placeholders; inspection art loads on open; only mana symbols build CDN URLs (Card
Symbols contract). Hover previews support pointer travel, focus and Escape;
activation cancels delayed previews; detached invokers, nav or newer requests
invalidate async inspection. DESIGN owns [art](DESIGN.md#art) and
[overlay focus/IME](DESIGN.md#overlays-and-controls).

## Deck workflows

- Grouping, primary/secondary purposes, tags and maybes are independent. Filters
  hide nonmatches while preserving selection, details and server totals (read-only
  decks omit find). `copy_limit` is server-supplied; never parse Oracle text.
- Review preserves cursor/drafts; accept-all follows spec §8.2; backend owns bases.
  Inbox = pending state; Activity = historical writes.
- `features/import`: new preview diffs against empty without writing; apply creates
  then imports (failed apply keeps ID for retry; close opens that deck). Undo
  replaces the store.
- `useDeckHeaderScroll` tracks native list offset, caches dimensions on resize and
  stops writes after folding with an equal spacer. Never intercept wheel events;
  panel scroll never folds header; find/review reveals and filter clear preserve
  scroll positions.

## Game launch

First mode: one human vs three bots. Cookie sign-in grants no native seat authority.

`@multiverse/game/server` mounts `/api/games`; deck-builder owns sessions,
Host/Origin, shared Actor rate limits and errors. Native I/O runs outside SQL
reservations with authority rechecked afterward.

Deck-builder's `./application` port checks human Actor/account and deck ownership,
capturing exact Oracle IDs/roles/quantities at the requested revision (no maybes).
The coordinator hashes and freezes capture, build/catalog identity and retry key
before native provisioning; recovery reads the immutable capture. Migrations,
capture constraints and account-deletion triggers stay in deck-builder's DB
(deletion retains only minimal native stop identities until acknowledged).

`@multiverse/game` owns admission, worker/bot lifetime, private journals and the
human-only proxy `/api/games/:id/native/{client-config.json,v1/...}` (exact command
bytes, same-origin seat 0, pre/post-I/O owner checks, generation fences;
[game manual](../../game/AGENTS.md),
[native lifecycle](../../../docs/game-engine-server.md#product-native-lifecycle)).
Multiverse wraps game hosted components lazily. `/play/games/:id` keeps the seat
File in component memory only (fenced against late grants; unmount/reload discards).
Launch requires exact approved native identity and deck admission.
[Client contracts](../../../docs/game-client.md) own journaling, Web Locks and
delivery; [Multiverse manual](../AGENTS.md#native-admission-configuration) owns
native config and [verification](../AGENTS.md#verification) plus
[browser regressions](../../deck-builder/AGENTS.md#browser-regressions) own checks.
