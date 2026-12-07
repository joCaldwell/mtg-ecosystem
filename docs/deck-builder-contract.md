# MTG Commander Deck Builder Contract

Kind: Contract.

## 1. Core model

- Humans and MCP agents share one `Actor` capability layer.
- The server computes all deck checks, counts, deltas and price estimates.
- Human approval is required for card edits on Paper decks.

## 2. Non-goals

- Independent of Card IR and the Rust game engine.
- No LLM calls or embeddings inside the backend.

## 4. Card data and search

### 4.1 Card data

Card facts come solely from Scryfall `oracle_cards`.

### 4.2 Search

Cross-deck membership is off by default; `include_my_decks: true` opts in.

### 4.3 Referring to cards

Card names resolve strictly against exact Scryfall names.

### 4.4 Prices

Wire fields: `cents`, `currency`, `store`, `as_of`, `source: "Scryfall"`. Unknown price is distinct from `0` (free).

### 4.5 Tokens and emblems

Tokens and emblems are excluded from normal deck membership and card search.

## 5. Decks

### 5.1 Model

Decks carry lifecycle state, cards, slots, tags, brief and power metadata.

### 5.2 Lifecycle and editing permissions

Lifecycle transitions (`paper`, `theorycrafted`, `archived`) are owner-only.

| Action | Theorycrafted | Paper | Archived |
| --- | --- | --- | --- |
| Agent card edits | Direct (`edit_cards`) | Accepted proposal | Read-only |
| Agent brief / power target | Accepted proposal | Accepted proposal | Read-only |
| Owner edits | Direct | Direct | Read-only |
| Organization, memories, assessments | Direct | Direct | Read-only |

### 5.3 Forks

Decision and memory history stays inside the owner boundary.

### 5.5 Physical assembly through tags

The `Have` tag proves physical card ownership.

### 5.7 Deck power

Power targets and bracket suggestions are advisory; owners approve target changes.

## 6. Documents

Agents propose edits to the owner's global profile and per-deck briefs; owners rule on them.

## 7. Memories

### 7.3 Writing

Agents never alter owner-touched memories.

### 7.5 Visibility

Memories are principal-scoped and never appear on shared or public views.

## 8. Proposals and decisions

Proposal edits apply as atomic groups, record logged decisions and support owner undo.

## 9. Checks

Deck checks are computed on demand by the server and never stored.

## 10. The agent interface

### 10.1 Transport and security

- Authenticate via personal bearer token or OAuth (authorization code + S256 PKCE, CIMD, loopback-only DCR).
- `GET /api/health` bypasses Host/Origin checks.
- Missing or unreadable resources return `404`; forbidden actions on readable resources return `403`.
- Logs hold no request/response payloads or secrets.

### 10.3 Tools

- `start_session` returns playbook, profile, global memories, roster, focus, unreviewed count and budget.
- **Owner-only actions** have no MCP tool: ruling on proposals/edits, changing lifecycle, importing over an existing deck, undo, changing visibility.
- **Focus:** stale at 3 m, absent at 30 m; stale implicit writes fail.
- **Guards and retries:** `expected_revision` guards membership; `idempotency_key` / `Idempotency-Key` replays identical requests for 24 h.

### 10.4 The playbook

Server instructions stay ≤512 chars and direct clients to `start_session`.

### 10.5 Linting what agents write

Stored agent prose writes card references as `[[Card Name]]`. Unresolved names fail the write with suggestions.

## 11. The app for people

- UI layout grants no permissions.
- Phones provide read and decision workflows.
- Sample decks are owner-seeded.

## 12. Archidekt and Moxfield interop

Paste-only import and export interop; no live external deck-site API calls.

## 17. Accounts, modes and roles

### 17.1 Modes and users

- Owner user 1 links only via an explicit timing-safe claim code while `auth_id IS NULL`.
- Handles are unique case-insensitive `[a-z0-9_-]{3,24}`.

### 17.2 Actor and permissions

Enforce human-only actions via `Actor.via` (`ui` vs `agent`), never attribution labels.

### 17.3 Attribution, tokens and live updates

Personal tokens are `dbk_` + 32 random bytes, stored SHA-256 hashed.

### 17.5 Account lifecycle

- UI-only export covers owned rows without auth secrets.
- Typed-handle-confirmed deletion removes owned data atomically; foreign content keeps non-login user-0 tombstones.
- Never commit personal contact information.

## 18. Sharing

### 18.2 Visibility

| Visibility | Read `/d/<slug>` | On `/u/<handle>` | Search engines |
| --- | --- | --- | --- |
| **Private** (default) | Owner only (`404` for others) | No | `noindex` |
| **Unlisted** | Anyone with link | No | `noindex` |
| **Public** | Anyone | Yes | Indexable |

- Slugs are 10-char base62 strings assigned on first leave from private.
- Visibility and decision-publishing changes are owner-UI only.

### 18.3 Who reads what

Public reads construct `PublicDeckState` from an explicit allowlist: deck metadata (no numeric ID/revision), live permitted parent, visible cards and maybes (empty `maybe_note` and `tag_ids`), slots, brief/engines, ordinary checks (excluding `power_*`), power target plus newest owner assessment, viewer-resolved price, optional published decisions and computed stats/tokens. Never expose memories, proposals, private notes/tags, Activity or numeric IDs.

### 18.4 Forks across owners

Cross-owner forks copy only list (maybes without notes), slots, thesis, constraints and engines — never the owner's history, tags, memories, ownership evidence, power assessments or proposals.

### 18.5 Pages

`/u/<handle>` returns `404` for unknown/deleted users or users without public decks.

### 18.6 Without an account

Anonymous hosted endpoints: `GET /api/public/decks/:slug`, `/export`, `GET /api/public/users/:handle`, deckless `/api/search`, `/api/resolve`, `/api/cards/:id/table`.

### 18.7 Agents

`get_deck`, `compare_decks` (`other`) and `fork_deck` (`deck`) accept viewable slugs; all other tools reject slugs.
