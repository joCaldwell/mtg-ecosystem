# Frontend architecture

Kind: Architecture.

React app in `packages/multiverse` (paths relative to `web/src`). [DESIGN.md](DESIGN.md) owns visuals.

## Application boundaries

- Rust owns rules and visibility.
- Multiverse uses deck-builder's `./host`, type-only `./contracts` and `./playtest`; game uses `./application`.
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

- Only `api` fetches; never hardcode card facts (`test/web-architecture.test.ts` enforces).
- Added pages need: feature, typed route, `SignedIn` composition, `src/page-paths.ts` allowlist entry and sidebar/phone decision.

## Routing and identity

- Browser never computes membership, checks or prices.
- No private query or SSE before auth.

## Game launch

- One human vs three automated opponents (bots for deck matches; bots or passive for boards).
- Coordinator hashes and freezes deck capture before provisioning.
- Proxy serves `/api/games/:id/native/{client-config.json,v1/...}`.
