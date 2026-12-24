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

Agents propose edits to the owner's profile and deck briefs; owners rule on them.

## 7. Memories

### 7.3 Writing

Agents never alter owner-touched memories.

### 7.5 Visibility

Memories are principal-scoped and never appear on shared or public views.

## 8. Proposals and decisions

The owner keeps or skips each waiting proposal change (a swap is one); Apply is one atomic act with one owner undo.

## 9. Checks

Deck checks are computed on demand by the server and never stored.

## 10. The agent interface

### 10.1 Transport and security

- Agents use personal bearer tokens or OAuth code + S256 PKCE. Registration uses CIMD, native DCR, or account-bound Gemini setup with an exact Google redirect URI and a once-shown secret.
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

Paste-only interop, no live deck-site APIs.

The import screen shows every name and commander it proposes; applying uses only what it sends back, for the deck revision it showed.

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
- Game titles and round summaries are private to the owner and deleted with the game. Only the host supplies results.
- A reported game's data outlives the owner deleting the game, not the account. The browser learns only sent or failed; games with a second human can't be reported.
- Never commit personal contact information.

## 18. Sharing

### 18.2 Visibility

| Visibility | Read `/d/<slug>` | On `/u/<handle>` | Search engines |
| --- | --- | --- | --- |
| **Private** (default) | Owner only (`404` for others) | No | `noindex` |
| **Playgroups** | Members of the owner's playgroups whom the owner hasn't blocked | No | `noindex` |
| **Unlisted** | Anyone with link | No | `noindex` |
| **Public** | Anyone | Yes | Indexable |

- Slugs are 10-char base62 strings assigned on first leave from private.
- Visibility and decision-publishing changes are owner-UI only.

### 18.3 Who reads what

Public reads construct `PublicDeckState` from an explicit allowlist: deck metadata (no numeric ID/revision), live permitted parent, visible cards and maybes (empty `maybe_note` and `tag_ids`), slots, brief/engines, ordinary checks (excluding `power_*`), power target plus newest owner assessment, viewer-resolved price, optional published decisions and computed stats/tokens. Never expose memories, proposals, private notes/tags, Activity or numeric IDs.

### 18.4 Forks across owners

Cross-owner forks copy only list (maybes without notes), slots, thesis, constraints and engines — never the owner's history, tags, memories, ownership evidence, power assessments or proposals.

### 18.5 Pages

- Show others the handle until a display name is chosen.
- `/u/<handle>`: handle, name, join month, banner, avatar, Public decks and latest 100 comments on visible, comments-enabled Public decks. No playgroups or presence. No comments for agents or blockers. Without Public decks use `noindex`.
- Choose banner and avatar independently from server-offered credited Scryfall printings.

### 18.6 Without an account

Anonymous hosted endpoints include stateless `POST /api/guest/deck` (browser-owned snapshots, no account access or durable writes), `GET /api/public/decks`, `GET /api/public/decks/:slug`, `/export`, `GET /api/public/users/:handle`, `GET /api/public/playgroup-links/:code` (a missing code charges the claim limiter), `GET/HEAD /api/card-images/public/{grid|art}/{face}/{printing}@{revision}`, deckless `/api/search`, `/api/resolve`, `/api/token-printings`, `/api/cards/:id/table`.

`GET /api/public/decks` lists Public tiles (§18.3). Copies count distinct cross-owner forkers. Filters: `q` (name/card/handle), `name`, `creator`, `commander` (oracle ID), repeated `include`/`exclude` (exact card names), `complete` (100 cards), `colors` (WUBRG or C), `max_cents`, `bracket`. Pagination/sorting follow `PublicDeckQuery`.

### 18.7 Agents

`get_deck`, `compare_decks` (`other`) and `fork_deck` (`deck`) accept viewable slugs; all other tools reject slugs. Agents read no comments (`PublicDeckState.comments` is null); a member's suggestion reaches them as a proposal by `@handle`.

### 18.8 Playgroups

- Maximum 20 members. Owners rename, set banners, remove members and disable links. Ownership passes by seniority. Empty groups dissolve. Departure deletes that member's posts, links, sent invites and mentions. Readmission after removal requires the owner's handle invite.
- Each member's new invite link replaces their previous one (default 7 days/5 uses, maximum 30 days/20 uses). Dead links reveal only name and banner.
- Chat and Activity show 60 entries each. Activity covers joins, decks shared after joining, daily adds/cuts and comments.

## 19. Community safety

Josh alone moderates.

### 19.1 Contact

- Playgroups are invite-only and mutual (§18.8).
- No direct messages between users.
- Online presence is visible only within shared playgroups.
- Playgroup games may use free-text chat; games with strangers use preset messages only.
- Members-only Chat follows §19.3 except for `[[card name]]` previews and links to decks in the reader’s group library.
- Only members of a playgroup the deck owner belongs to, unblocked by the owner, can suggest changes: one proposal of adds within the deck's identity, cuts, swaps, reasons and a note (≤1,000 characters, ≤30 cards) to the owner's Inbox.
- No games between strangers until we run trusted servers and plan that play separately; a self-hosted server's owner sees every hidden zone.

### 19.2 Blocking

- Blocks are one-way and silent. A blocked user cannot comment on the blocker's decks, invite them or be seated with them, and their comments are hidden from the blocker everywhere.
- In playgroups a block either way hides each one's posts, feed events and presence from the other and silently drops a handle invite. A link reads as expired to someone a member blocked; someone who blocked a member must unblock to join. A later block or ban voids pending invites; a banned member's links read as expired. Signed-out previews ignore blocks.
- Blocks cannot hide Public decks or profiles; the block dialog says so.

### 19.3 Comments

- Plain text, at most 1,000 characters, flat with @-mentions; no images and no clickable links.
- Deck owners may delete any comment on their deck and turn comments off per deck; off also hides existing comments from everyone but the owner.
- Anyone who can read a deck can read its comments; only signed-in users post.
- A comment notifies the owner and mentioned readers (Inbox) and shared playgroups' feeds; a block either way sends nothing.
- Commenting, posting, inviting, joining, reporting and blocking are UI-only (`Actor.via = ui`); agents get no tools for them.

### 19.4 Names and text

- Reserved handles also cover staff and brand names (admin, mod, official, support, multiverse, wotc and similar).
- Handles and display names reject a slur blocklist; display names (≤40 characters) also reject reserved words. Comments get no automatic word filter.
- The blocklist is `packages/deck-builder/src/slurs.txt`, which cites its source; matching folds case, separators and digit-for-letter swaps. A sign-in whose handle is reserved or blocked starts as `player` and must choose another. Existing accounts that match are queued as profile reports, never renamed.

### 19.5 Limits

- Hourly caps (established / under 24 hours): comments 60 / 10, suggestions 20 / 3, reports 10 / 3, blocks 30 / 10, new decks and forks 100 / 20, publishing 60 / 10, posts 60 / 10, invites 30 / 5, invite links 20 / 3, new playgroups 10 / 2. Counters live in server memory. Over a cap answers 429 with `Retry-After`.
- Users must be 13 or older: creating an account needs a ticked "I'm 13 or older" box, stored as `age_confirmed_at`. Accounts created before the box stay unconfirmed.

### 19.6 Reports and moderation

- Reports reach an admin-only queue. Admin actions are hide, suspend (read-only account) and ban; each is logged with actor, target, reason and time.
- Reports cover decks, profiles, deck comments, playgroup posts and playgroup names, one per user per target; only members report inside a playgroup. A hidden post or comment shows only to its author; a hidden playgroup name reads "Playgroup" and its links stop; three distinct reporters hide the target until an admin dismisses it. A hidden deck or profile, or a hidden or banned owner's decks and profile, answer 404 to all but the owner and admins and leave every list and link.
- A suspended account can read, export, delete itself, sign out, block, unblock, leave playgroups, mark mentions and comments read, delete comments, turn comments off and make decks private; every other write refuses everywhere.
- A ban ends sessions, tokens, grants and paired servers and records digests of the email and every linked provider account; a later suspend leaves it in place. Admins cannot be suspended or banned.
- One account may link several sign-in identities; a ban blocks them all from signing in or creating an account.
- Appeals go to the operator contact address.

### 19.7 Views

Deck views count unique non-owner viewers per deck per day, never known crawlers or link-preview bots; raw IP addresses are never stored.

- A view is a `GET` of `/api/public/decks/:slug` (Public or Unlisted); exports and agent reads are not views.
- Every viewer is stored only as an HMAC, under the UTC day's salt, of their user id or, signed out, their IP bucket alone. The salt lives in server memory and is never written, so a restart mid-day can count a viewer twice.
- Shown counts and Most viewed cover the last 30 UTC days; older rows are deleted when the salt rotates.

### 19.8 Deletion

Deleting an account deletes its comments and playgroup posts and hands its playgroups over (§18.8); a comment others replied to leaves a user-0 "deleted account" placeholder.
