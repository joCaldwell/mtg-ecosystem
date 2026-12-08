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

Agents propose edits to the owner's global profile (Settings ▸ About you) and per-deck briefs; owners rule on them.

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

`/u/<handle>` returns `404` for unknown/deleted users or users without public decks.

### 18.6 Without an account

Anonymous hosted endpoints: `GET /api/public/decks`, `GET /api/public/decks/:slug`, `/export`, `GET /api/public/users/:handle`, `GET /api/public/playgroup-links/:code` (a missing code charges the claim limiter), deckless `/api/search`, `/api/resolve`, `/api/cards/:id/table`.

`GET /api/public/decks` (Browse) lists Public decks only, as tiles drawn from the §18.3 allowlist: slug, name, category, owner handle, colour identity, commanders with credited art, card count, price in the viewer's currency, the owner's target bracket, views, copies (people who forked it across owners) and when it became Public. Parameters: `q` (deck name, main-deck card or owner handle), `colors` (exact identity, WUBRG order, `C` for colourless), `max_cents`, `bracket` (1–5), `commander` (oracle id), `sort` (`views` default, `copies`, `new`), `page`, `limit` (≤48). Returns `{decks, total, currency, next_page, commander}`; `commander` names the filter's card (`{oracle_id, name}`), else null.

### 18.7 Agents

`get_deck`, `compare_decks` (`other`) and `fork_deck` (`deck`) accept viewable slugs; all other tools reject slugs.

### 18.8 Playgroups

- At most 20 members. The owner renames, sets the banner, removes members and turns links off; an owner who leaves hands over to the longest-standing member, and the last to leave deletes it. Leaving or removal deletes that member's posts, links, sent invites and mentions there. A removed member rejoins only through the owner's handle invite; links read as expired to them.
- Invite links: any member makes one (default 7 days and 5 uses, at most 30 and 20); it replaces their last. A dead link shows only the name and banner.
- The feed: posts, joins, decks shared after their owner joined, and their later daily adds and cuts.

## 19. Community safety

Every social feature (playgroups, comments, invites, presence, public play) ships with these rules; none ships before them. Josh is the only moderator, so prevention and self-protection come first and the report queue stays small.

### 19.1 Contact

- Playgroups are invite-only and mutual; anyone may leave, and the creator may remove members.
- No direct messages between users.
- Online presence is visible only within shared playgroups.
- Playgroup games may use free-text chat; games with strangers use preset messages only.
- Playgroup posts follow the comment rules and are visible only to members.
- Only members of a playgroup the deck owner belongs to can suggest changes to a deck.
- No games between strangers until we run trusted servers and plan that play separately; a self-hosted server's owner sees every hidden zone.

### 19.2 Blocking

- Blocks are one-way and silent. A blocked user cannot comment on the blocker's decks, invite them or be seated with them, and their comments are hidden from the blocker everywhere.
- In playgroups a block either way hides each one's posts, feed events and presence from the other and silently drops a handle invite. A link reads as expired to someone a member blocked; someone who blocked a member must unblock to join. A pending invite a later block or ban undoes disappears; a banned member's links read as expired. A signed-out preview cannot apply blocks.
- Blocking cannot hide public decks, which anyone can read signed out; the block dialog says so.

### 19.3 Comments

- Plain text, at most 1,000 characters, flat with @-mentions; no images and no clickable links.
- Deck owners may delete any comment on their deck and turn comments off per deck.
- Anyone who can read a deck can read its comments; only signed-in users post.
- Commenting, posting, inviting, joining, reporting and blocking are UI-only (`Actor.via = ui`); agents get no tools for them.

### 19.4 Names and text

- Reserved handles also cover staff and brand names (admin, mod, official, support, multiverse, wotc and similar).
- Handles and display names reject a slur blocklist. Comments get no automatic word filter.
- The blocklist is `packages/deck-builder/src/slurs.txt`, which cites its source; matching folds case, separators and digit-for-letter swaps. A sign-in whose handle is reserved or blocked starts as `player` and must choose another. Existing accounts that match are queued as profile reports, never renamed.

### 19.5 Limits

- Every account has per-hour caps on comments and invites; accounts under 24 hours old get lower caps.
- Hourly caps (established / under 24 hours): reports 10 / 3, blocks 30 / 10, new decks and forks 100 / 20, publishing 60 / 10, posts 60 / 10, invites 30 / 5, invite links 20 / 3, new playgroups 10 / 2. Counters live in server memory. Over a cap answers 429 with `Retry-After` and a sentence saying when to try again.
- Users must be 13 or older: creating an account needs a ticked "I'm 13 or older" box, stored as `age_confirmed_at`. Accounts created before the box stay unconfirmed.

### 19.6 Reports and moderation

- Users can report a comment, a profile, a deck's name or text, or a player after a game.
- Reports reach an admin-only queue. Admin actions are hide, suspend (read-only account) and ban; each is logged with actor, target, reason and time.
- Content reported by several distinct users is hidden until reviewed.
- Reports cover decks, profiles, playgroup posts and playgroup names, one per user per target; only members report inside a playgroup. A hidden post shows only to its author; a hidden playgroup name reads "Playgroup" and its links stop; three distinct reporters hide the target until an admin dismisses it. A hidden deck, or any deck of a hidden or banned owner, answers 404 to everyone but its owner and admins and leaves every list and fork link.
- A suspended account can read, export, delete itself, sign out, block, unblock, leave playgroups, mark mentions read and make decks private; every other write refuses, over MCP and in games too.
- A ban ends sessions, tokens, grants and paired servers and records digests of the email and every linked provider account; a later suspend leaves it in place. Admins cannot be suspended or banned.
- Sign-in providers may grow beyond Discord; one account may link several identities, and a ban blocks every linked identity from signing in or creating a new account.
- Appeals go to the operator contact address.

### 19.7 Views

Deck views count unique non-owner viewers per deck per day. A signed-out viewer is identified by a hash with a salt that rotates daily; raw IP addresses are never stored. Known crawlers and link-preview bots are not counted.

- A view is a `GET` of `/api/public/decks/:slug` (Public or Unlisted); exports and agent reads are not views.
- Every viewer is stored only as an HMAC, under the UTC day's salt, of their user id or, signed out, their IP bucket alone (a new user agent is not a new viewer). The salt lives in server memory and is never written, so a restart mid-day can count a viewer twice.
- Shown counts and Most viewed cover the last 30 UTC days; older rows are deleted when the salt rotates.

### 19.8 Deletion

Deleting an account deletes its comments and playgroup posts and hands its playgroups over (§18.8); a comment others replied to leaves a user-0 "deleted account" placeholder.
