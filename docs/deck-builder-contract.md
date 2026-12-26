# MTG Commander Deck Builder Contract

Kind: Contract.

## 1. Core model

Humans and agents share `Actor` permissions; server computes checks, counts, deltas and prices.

## 2. Non-goals

Independent of Card IR and Rust rules; no backend LLM calls or embeddings.

## 4. Card data and search

- `oracle_cards` supplies rules; `default_cards` supplies optional per-copy art/finish (cut defaults first, then newest picks; keep delisted set/number/finish).
- Exact Scryfall names only; exclude tokens/emblems from membership and search; cross-deck membership requires `include_my_decks: true`.
- Scryfall daily price estimates: unknown differs from free (`0`); price exact finishes, defaults cheapest; compare complete totals only.

## 5. Decks

A deck has one format; [its row](../packages/game-engine/crates/contracts/formats.json) decides size, copies, legality and commanders. Changing format keeps every card: checks name what is illegal, and commanders become ordinary cards where the format has none.

Where the row allows a sideboard, a card has one row with a count and printings for each pile; tags, slots and role belong to the card. Copies count over both piles, everything else (curve, price of the deck, statistics) over the deck alone. A move is one act and one undo. A maybe is never in the sideboard. Changing to a format without one moves those copies into the deck.

Only owners change lifecycle (`paper`, `theorycrafted`, `archived`). Theorycrafted: agent `edit_cards`; Paper: accepted proposals; Archived: read-only. Agent brief and power-target edits always need owner approval; organization, memories and assessments are direct on non-Archived decks. Keep decisions and memories inside the owner boundary. `Have` proves physical ownership. Power targets and brackets are advisory.

## 6. Documents

Agents propose profile and brief edits; owners rule on them.

## 7. Memories

Agents never alter owner-touched memories. Memories are principal-scoped and never appear on shared or public views.

## 8. Proposals and decisions

Owner keeps or skips each waiting change (a swap is one); Apply is atomic with one undo.

## 9. Checks

Deck checks compute on demand, never stored.

## 10. The agent interface

- Auth: personal bearer tokens or OAuth code + S256 PKCE (CIMD, native DCR, or account-bound Gemini with exact Google redirect URI and once-shown secret). `GET /api/health` bypasses Host/Origin. Unreadable → `404`; forbidden on readable → `403`. No payloads or secrets in logs.
- No MCP tool for owner-only actions (ruling, lifecycle, import-over-deck, undo, visibility). Focus stales at 3 m and expires at 30 m (stale implicit writes fail). `expected_revision` guards membership; `idempotency_key` / `Idempotency-Key` replays identical requests for 24 h.
- Server instructions stay ≤512 chars pointing to `start_session`. Stored agent prose writes `[[Card Name]]`; unresolved names fail with suggestions.

## 11. The app for people

UI layout grants no permissions. Phones provide read and decision workflows. Sample decks are owner-seeded.

## 12. Archidekt and Moxfield interop

Paste-only interop; no live deck-site APIs. Import applies only what the preview screen sends back for that revision.

## 17. Accounts, modes and roles

User 1 links only via timing-safe claim code while `auth_id IS NULL`. Handles: unique case-insensitive `[a-z0-9_-]{3,24}`. Gate human-only actions on `Actor.via` (`ui` vs `agent`), never attribution labels. Personal tokens: `dbk_` + 32 random bytes, SHA-256 stored.

### 17.5 Account lifecycle

- UI-only export omits auth secrets and the other seats' decks of a game. Typed-handle deletion removes owned data atomically; foreign content keeps non-login user-0 tombstones. A shared game is exported as its owner's `GameView`, never its coordinator record.
- Each person has a private record of a game they played: seat, title, rounds, replay, and of others only what their recap shows. Nobody else reads it, the game's owner and host included. It outlives the game and the host's account, and goes when its person removes it or closes their account. Results come only from the host. While a game runs, a record says nothing of how it stands, and an upload that claims a result gets one fixed refusal.
- Reported game data outlives game deletion, not account deletion; browser learns only sent/failed; multi-human games cannot be reported.
- Never commit personal contact info.

## 18. Sharing

### 18.2 Visibility

- **Private** (default): owner only (`404` to others). **Playgroups**: unblocked playgroup peers. **Unlisted**: anyone with link. **Public**: anyone, on `/u/<handle>`, indexable. Non-Public views are `noindex`.
- 10-char base62 slug assigned on first leave from private. Visibility and decision-publishing are owner-UI only.

### 18.3 Who reads what

Public reads build `PublicDeckState` from an explicit allowlist: never expose memories, proposals, private notes/tags (`maybe_note`/`tag_ids` empty), `power_*` checks, non-owner assessments, Activity or numeric IDs/revisions.

### 18.4 Forks across owners

Cross-owner forks copy only list (no maybe notes), slots, thesis, constraints and engines — never history, tags, memories, ownership evidence, power assessments or proposals.

### 18.5 Pages

Show handle until display name is chosen. `/u/<handle>` shows handle, chosen name, join month, independently chosen credited Scryfall banner/avatar, Public decks and latest 100 comments on visible comments-enabled Public decks (no playgroups/presence; no comments for agents/blockers; `noindex` without Public decks).

### 18.6 Without an account

Anonymous hosted endpoints are read-only public/catalog routes (`publicRoute` and public card images in `app.ts`: decks, exports, comments, profiles, playgroup and lobby link previews, card images, deckless search/resolve/tokens/printings) plus stateless `POST /api/guest/deck` (no account access or durable writes). Unknown playgroup and lobby codes charge the claim limiter. `GET /api/public/decks` lists Public tiles only (§18.3); copies count distinct cross-owner forkers (`PublicDeckQuery`).

### 18.7 Agents

Only `get_deck`, `compare_decks` (`other`) and `fork_deck` (`deck`) accept viewable slugs. Agents read no comments (`comments: null`); peer suggestions arrive as `@handle` proposals.

### 18.8 Playgroups

Max 20 members; owner manages, removes members and disables links; seniority inherits ownership; empty dissolves. Departure purges that member's posts, links, invites and mentions; removed members need owner handle invite. One active link/member (default 7 d/5 uses, max 30 d/20 uses); dead links reveal only name/banner. Chat and Activity cap at 60.

### 18.9 Playing together

Only admins create lobbies, on their own server. Two to six seats. Guests take free seats first, then the highest numbered bot. Its deck returns when they leave. Only people confirm Ready. Precon lists are open. Personal decks reveal only commanders, art and the number of substitutions. Only the owner sees problems and agrees to the exact basic lands for this game. Presence lasts 30 seconds. Current members who played the latest game can signal a rematch from its end screen or recap while the lobby is open. Interest expires with presence and never counts as Ready. Invite links last 24 hours or until replaced, closed or started. Removal survives link changes. An open lobby expires after 24 hours without changes.

- [`together.ts`](../packages/deck-builder/src/together.ts) names every route's callers. Everyone else gets `404`, as if nothing were there. UI only, no MCP tools.
- Account IDs, sign-in names, others' links and whoever was removed reach no browser. People are handles.
- Ready holds for one revision. Changing the players, chosen decks, server build, playable list or table size requires fresh consent. Start rechecks the selected deck revisions and substitutions before admission and at commit.
- `game_grants` determines seat access. Leaving permanently gives up that game's seat but keeps the lobby place. The host can still manage the game on their server. A game never stops being shared.
- After two minutes away, another player can have the table pass for the absent player until they return. After 30 minutes without an answer a bot takes over until they return. Leaving or losing access is permanent for that game. A bot plays on unless no person remains or the host's account or server is gone. Conceding eliminates the player without a replacement.
- A block parts two people at one table in the lobby and in unfinished games: the guest goes if the other is its host, otherwise the blocker. A ban removes the person everywhere and closes their lobbies. A deleted account's seat stays as `deleted_account`.
- The coordinator reserves all players through `ApplicationPorts.lobbies.freeze`, then calls `commit` with the game rows in one transaction or `release` with the frozen revision. After two minutes an abandoned reservation expires. Reopening requires fresh consent.

## 19. Community safety

Josh alone moderates.

### 19.1 Contact

- Playgroups are invite-only and mutual (§18.8); no DMs; online presence only in shared playgroups.
- Free-text game chat only in playgroup games; strangers get preset messages only. No games between strangers until trusted servers exist and that play is planned separately (self-hosted owner sees hidden zones).
- Members-only Chat adds `[[card name]]` previews and group-library deck links to §19.3.
- Unblocked playgroup peers may suggest one proposal within deck identity (≤1,000 chars, ≤30 cards) to owner's Inbox.

### 19.2 Blocking

- One-way and silent: blocked users cannot comment on blocker's decks, invite or sit with them, and their comments hide from blocker everywhere.
- In playgroups, either-way blocks hide posts, feed events and presence, and drop handle invites. Links read expired to someone a member blocked; someone who blocked a member must unblock to join. Later blocks/bans void pending invites; banned links read expired; signed-out previews ignore blocks.
- Blocks never hide Public decks or profiles (dialog states this).

### 19.3 Comments

Plain text ≤1,000 chars, flat with @-mentions, no images/links. Owners delete any comment and toggle comments off (hides existing from non-owners). Deck readers read; signed-in UI posts. Notify owner, mentioned readers and shared playgroup feeds (suppressed by either-way blocks). Social writes (comment, post, invite, join, report, block) are UI-only (`Actor.via = ui`), no MCP tools.

### 19.4 Names and text

Handles and display names (≤40 chars) reject `packages/deck-builder/src/slurs.txt` (case/separator/leetspeak-folded) and reserved staff/brand names; no comment filter. Refused sign-in handles start as `player` until re-chosen; existing matches queue as profile reports, never auto-renamed.

### 19.5 Limits

In-memory hourly caps (`ACTION_LIMITS` in `safety.ts`, tighter <24 h) return `429` + `Retry-After`. Users must be 13+ (`age_confirmed_at`; earlier accounts stay unconfirmed).

### 19.6 Reports and moderation

- Admin-only queue (`dismiss`, `hide`, `suspend`, `ban`), logged with actor, target, reason and time.
- One report/user/target (decks, profiles, comments, posts, playgroup names; playgroup targets members-only); 3 reporters auto-hide until dismissed. Hidden posts/comments show only to author; hidden playgroup names read "Playgroup" and stop links; hidden/banned decks and profiles return `404` to non-owner/non-admins and leave lists/links.
- Suspended accounts stay read-only except exit/safety controls (`stillWritable` in `app.ts`: export, delete, sign out, revocations, blocks, leaving playgroups, lobbies and games, mark read, comment cleanup, privatizing decks, reporting UI focus).
- Bans revoke sessions, tokens and grants, end paired-server connections and reject their auth, and digest email + all provider accounts on the user to block sign-in/re-registration; suspend never lifts a ban; admins cannot be suspended/banned. Appeals go to operator contact email.

### 19.7 Views

Count unique non-owner, non-bot `GET /api/public/decks/:slug` (Public/Unlisted only) per UTC day via in-memory daily-salted HMAC of user ID or IP bucket (never raw IP; restarts may double-count). Retain 30 UTC days; prune on salt rotation.

### 19.8 Deletion

Removes comments and posts and hands over playgroups (§18.8); replied-to comments leave a user-0 placeholder.
