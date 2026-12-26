# Frontend architecture

Kind: Architecture.

React app in `packages/multiverse` (paths relative to `web/src`). [DESIGN.md](DESIGN.md) owns visuals.

## Application boundaries

- Rust owns rules and visibility.
- Multiverse uses deck-builder's `./host`, `./card-names`, `./playtest`, `./playtest/session`, `./together` and type-only `./contracts`; game uses `./application`.
- Live and solo tables share `@multiverse/game-ui`.

## Layers

| Layer | Owns | May import |
| --- | --- | --- |
| `design` | Tokens, document styles | — |
| `ui` | Generic controls | Design CSS variables |
| `mtg` | Card presentation | `ui`, `domain`, public game-ui |
| `domain` | Pure transforms | Type-only `api/client.ts` |
| `api` | Typed HTTP, queries, SSE | `api`; type-only backend/game contracts |
| `features/x` | Screen/workflow | `ui`, `mtg`, `domain`, `api`, app hooks; features via `index.ts` |
| `app` | Routes, shells, providers | All layers |

- Only `api` fetches (`test/web-architecture.test.ts` enforces package boundaries, lazy game loading, `.tsx` fetch isolation, pure barrels and `useWindowScroll`); never hardcode card facts.
- Added pages need: feature, typed route, `SignedIn` composition, `src/page-paths.ts` allowlist entry and sidebar/phone decision.

## Routing and identity

- Browser never computes membership, checks or prices.
- No private query or SSE before auth.

## Game launch

- One human vs one to five automated opponents (bots for deck matches; bots or passive for boards).
- Coordinator hashes and freezes deck capture before provisioning.
- Proxy serves `/api/games/:id/native/{client-config.json,v1/...}`, every game held to `game/server/native-routes.ts`.
- Browsers get `GameView`, never the game record: their own deck, and of every other seat its handle, commanders and result. A rematch names only the game. A refusal names cards of the player’s own deck, or of decks the same request chose.
