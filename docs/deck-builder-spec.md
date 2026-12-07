# MTG Commander Deck Builder — Build Spec (v3)

Kind: Contract.

Deck/account behavior and public compatibility; section numbers stay stable for
source comments. [Architecture](../packages/multiverse/web/ARCHITECTURE.md) and
[design](../packages/multiverse/web/DESIGN.md) own browser implementation/visuals;
[operations](../packages/deck-builder/OPERATIONS.md) owns commands.

## 1. What this is

A Commander deck library driven by humans and external MCP agents via one
Actor-scoped capability layer. The app stores validated records, computes state and
audits writes; interpretation happens outside. Mandatory invariants: exact card
facts, server-computed counts/checks, human approval of Paper membership, visible
attributed agent writes and authorization below both HTTP and MCP
([capability constraints](../packages/deck-builder/AGENTS.md#capability-constraints)).

## 2. Non-goals

No model calls/embeddings, chat/transcripts, external recommendation data, sync,
printing inventory/reservations, co-owners or non-Commander formats. Scryfall
supplies card facts/prices; stored CDN images load on demand. Suggestions and native
game launch keep separate gates. The library has no Card IR or engine dependency.

## 3. The knowledge model

| Kind | Authority and use |
| --- | --- |
| Records | App-owned cards, decks, decisions/proposals, counts and Activity; read on demand |
| Documents | Owner's global profile / per-deck brief; agents propose edits |
| Memories | Attributed preference/reason/outcome statements; loaded by scope and searched |

Never copy computable records or card text into memory. Documents are confirmed
owner voice; memories capture learning and mark inferred statements.

## 4. Card data and search

### 4.1 Card data

SQLite/FTS5 ingests Scryfall `oracle_cards` (one row per `oracle_id`): exact facts,
colour identity, Commander legality, nullable `game_changer`, stored image/art
URLs/artist and retirement (`src/cards.ts`). Never derive identity from text;
Commander eligibility is separate.
[Operations](../packages/deck-builder/OPERATIONS.md#card-refresh-and-scheduled-jobs)
owns schedules, locks and recovery.

Malformed, duplicate or truncated input (<90% of active cards) leaves live facts
untouched; failed publishes retry without deleting deck contents. Absent IDs retire
(refs, history and images stay resolvable; search hides them except in a named
containing deck; checks flag them; returning IDs reactivate). Images are ingested
facts, never runtime lookups.

### 4.2 Search

Scryfall syntax subset (`t:`, `o:`, `cmc`/`mv`, `id:`/`id<=`, `c:`, `pow`/`tou`,
`usd`/`eur` §4.4, `is:`) plus `slot:` and `tag:` (code cites Scryfall docs per
operator). Deck-named search pre-filters to deck colour identity, marks deck/maybe
membership and attaches linked memories (§7.2) and prior decisions (§8.3).
**Cross-deck membership is off by default** (`include_my_decks: true` enables it).

### 4.3 Referring to cards

Agents name cards by **exact name** or `oracle_id` (never fuzzy; full names beat
face names). Unresolved names fail the **whole call** with suggestions; ambiguous
names fail with candidate `oracle_id`s. App records use short integer IDs beside names.

### 4.4 Prices

Whole-cent estimates of the cheapest playable paper printing per store (not the
owner's copy) from Scryfall `default_cards`: TCGplayer USD and Cardmarket EUR across
nonfoil/foil/etched, excluding oversized/memorabilia; ties break by set, collector
number, finish ([card objects](https://scryfall.com/docs/api/cards),
[price sources](https://scryfall.com/docs/faqs/where-do-scryfall-prices-come-from-7),
[syntax](https://scryfall.com/docs/syntax#prices)). Users pick USD/EUR and a
compatible store or Lowest (no FX); missing/corrupt prefs default to USD/Lowest.
UI-only `setPriceSource` saves the pair atomically and rejects explicit null; agents
cannot set it. One actor-taking resolver serves personal reads; public reads use the
viewer's preference or USD/Lowest, never the owner's.

Wire fields: `cents`, `currency`, `store`, `as_of`, `source: "Scryfall"`; missing is
unknown, not free. Totals count copies/companions, exclude maybes and report
distinct unpriced cards; pending projections report signed unpriced deltas. Exports,
history and memories are price-free. `usd`/`eur` search uses chosen store else
Lowest; unpriced cards match no comparison (incl. `!=`) but match its negation.
Quotes >24h old are stale. No price history, buy links or printing collection.
Refresh atomically replaces both stores/date per `(oracle_id, store)`; failure keeps
prior quotes.

### 4.5 Tokens and emblems

Deck reads return distinct sorted Scryfall-related tokens/emblems (stored
facts/images) with visible producers in main/commanders/companions (never maybes or
pending proposals). `producer_count` counts producing cards, not token quantities.
Tokens never enter membership, counts, checks, prices or exports; same names with
different Oracle IDs stay distinct (reference links, not rules evaluation).

Token/link tables publish atomically with prices; failure keeps prior facts and
retirement keeps known links. `tokens_status` distinguishes uninitialized from
ready-empty. Related printing IDs map to token Oracle IDs; `combo_piece` marks
emblems. Only supplement: bounded Scryfall
[collection](https://scryfall.com/docs/api/cards/collection) lookup for rare
non-English [related printings](https://scryfall.com/docs/api/cards#related-card-objects);
no card-name lists or browser Scryfall calls.

## 5. Decks

### 5.1 Model

- Target **100 cards** including commanders (0–2 commanders + Background; Companion
  is outside 100).
- Deck stores colour identity; invalidating commander changes surface as checks (§9).
- Deck-card rows: card, quantity, role (`card`/`commander`/`companion`), optional
  primary slot, secondary slots, tags and `maybe` (outside 100).
- Every membership change bumps **revision**. Lifecycle `category`: `paper`,
  `theorycrafted`, `archived`.

### 5.2 Lifecycle and editing permissions

No Draft/Active flag; only the owner changes lifecycle.

| | Theorycrafted | Paper | Archived |
| --- | --- | --- | --- |
| Agent changes cards | Directly (`edit_cards`) | Accepted proposal | Read-only |
| Agent changes brief/power target | Accepted proposal | Accepted proposal | Read-only |
| Owner edits | Directly | Directly | Read-only |
| Organization, memories, assessments | Direct | Direct | Read-only |

Agent-created decks and forks start Theorycrafted. Archived decks remain viewable,
exportable, comparable, forkable and shareable (§18.2); until restored, no renames,
deletes, edits or rulings, and pending proposals leave Inbox.

### 5.3 Forks

`fork_deck` copies list, organization, brief and deck memories into a Theorycrafted
deck recording its parent (`compare_decks` default); copies diverge, and owners may
set/clear parent. No snapshots or DAG. Cross-owner forks follow §18.4 (copying only
permitted list/slots/brief fields, never tags, memories, ownership evidence, power
data, proposals, playtest state or log history); card history never crosses the
owner boundary.

### 5.4 Slots, tags and the maybe list

Slots = purpose; tags = sourcing/status. Cards have an optional primary slot and
distinct secondary slots (never the same slot in both). Only primary copies count
toward soft targets (commanders in the 100 count; maybes/companions do not);
secondary/total coverage are separate server values. Never derive card count from slots.

Tags are per-deck with stable IDs, case-insensitive uniqueness and reserved-name /
near-duplicate validation; assignments are unique per deck/card/tag via composite
FKs and shared across copies (no global, hierarchical, saved-filter or per-copy
tags). Slot/tag names cannot equal a card type (singular/plural) or search prefix
(`land destruction` is valid). Archidekt categories map to slots/roles; tags do not
round-trip (§12). Filters combine name search with any/all tags (optionally
inverted) across all zones incl. maybes; totals and review scope stay whole-deck.

Organization writes are direct on editable decks, attributed and revision-neutral.
Filing replaces tags and purposes atomically (promoting to secondary drops the
primary duplicate; assigning both fails). Removing a slot, parking, forks (remapped
IDs) and undo preserve other assignments. `slot:` matches either purpose; `slot:none`
means no primary. `file_cards.remove_unused_tags` aborts if any named tag is assigned.

### 5.5 Physical assembly through tags

Assembly uses per-deck tags (no dedicated field/tool/export). **`Have` is an
explicit ownership statement:** assigning it or renaming an assigned tag to `Have`
records owned status with unknown quantity/availability unless more precise evidence
exists. Removing `Have` retracts nothing. `Keep`, `Ordered`, engines, memories and
source membership prove no ownership; source quantities never sum into an inventory.
Evidence survives membership, tags, forks and deck deletion; corrections are new
statements with a basis (§10.6).

### 5.6 Deck lifecycle

Lifecycle changes are revision-neutral. Owners/agents rename or delete only editable
decks; deletion removes deck records/memories while keeping global memories and
other forks. Only Paper counts in collection/player stats; ancestry traverses other
lifecycles without counting them. Stored `ruling_reason` renders as `decision_reason`.

### 5.7 Deck power: target and current assessment

Optional target and revision-bound assessment capture intent, usual/occasional win
turns, consistency, resilience, interaction, win conditions, infinite combos, extra
turns and mass land denial (unknown stays unknown). A fitting assessment falls in
the target's usual range (outliers are not usual turns). Targets may cap Game
Changers (counted from nullable `game_changer` incl. commanders/companions, excl.
maybes).

Suggested brackets 1–5 explain inputs/conflicts (never averaged or certified): usual
turn 7–8 exceeds Core (8-turn), ≤6 exceeds Upgraded (6-turn); outliers alone never
raise a bracket; Game Changers, early two-card infinites, chained extra turns and
mass land denial can impose higher brackets (exhibition exceptions need pod
agreement). Mapping follows
[October](https://magic.wizards.com/en/news/announcements/commander-brackets-beta-update-october-21-2025)
and [February](https://magic.wizards.com/en/news/announcements/commander-brackets-beta-update-february-9-2026)
guidance, independent of legality.

Assessments store author/date/revision, `list|goldfish|games` evidence,
`tentative|supported` confidence, linted reasoning and captured Game Changer facts
(never invent games); latest 20 return. Membership changes flag review; stale writes
reject; agents cannot replace an owner's same-revision assessment. Writes are direct,
revision-neutral and logged in Activity. Forks copy targets and start unassessed.

## 6. Documents

Owner directly edits one global profile (tastes/playgroup/power/budget, Markdown,
~600-word soft cap) and per-deck brief (thesis, constraints, named engines with
descriptions and exact required pieces whose presence is computed). Both load at
their scope. On editable decks, agents propose replacement text with a reason for
owner diff review; settled memories may fold into documents and retire after approval.

## 7. Memories

### 7.1 Shape

One short linted statement/reason, global or deck scope, optional card links,
stated/inferred basis, principal/via/label attribution, optional source
decision/revision, timestamps and active/superseded/retired status. Supersession
links the retained old row to its replacement.

### 7.2 Scope and surfacing

Principal-global memories load at session start, deck memories with the deck, and
linked-card memories follow that principal's cards into lookups, searches and
proposal responses. Everything else uses scoped FTS `search_memories`.

### 7.3 Writing

`remember` writes directly and returns similar reachable memories so agents revise
before adding (irrelevant scopes cannot crowd out duplicates). All scopes/sources/
mutations stay principal-owned. Agents never delete memories or edit/supersede/
retire/restore/confirm an owner-touched one (`actor.via` decides human authority);
they may add a separate disagreement. Only owners confirm (inferred → stated).
Retired rows stay stored but leave loading/search. Game observations keep observed
revision; never invent evidence or store computable records, card text or web claims
as preferences.

### 7.4 Budgets and upkeep

Configurable defaults: ~1,500 estimated global tokens, ~1,000/deck; newest-revised
fitting memories load, reporting omissions. Agents consolidate duplicates, supersede
changes, promote cross-deck patterns and propose document edits (no app model calls).

### 7.5 Visibility

Owner browses/filters/edits/retires/restores by scope/card/deck with basis, author
and source visible. Agent writes appear in Activity; no hidden learning store.

## 8. Proposals and decisions

Stored reasons, memories, summaries and briefs keep their original text.

### 8.1 Proposals

On Paper, agents propose membership edits via `propose_changes`: one-line summary
and items each adding/cutting one copy with a reason. Cuts may set `to_maybe` to
park with slot and tags, shown before ruling (`edit_cards` accepts `to_maybe` on
Theorycrafted; multi-copy cards cannot park). **Grouped** items rule atomically.
Response returns pending delta vs 100 and slot targets, plus linked memories and
prior decisions (§8.3).

### 8.2 Decisions

Owner rules per item, group or proposal with an **optional free-text reason**.
“Accept all” is one atomic batch at the clicked revision, acknowledging only
already-stale proposals; any conflict rolls back the batch. Proposals use
`ConfirmDialog`, never native confirms.

Every decision, owner edit and import writes a **decisions log** row (deck, card,
action, outcome, reason, proposal, author, timestamp, resulting revision). The log
is version history; **undo reverses a log entry**. Imports write one entry carrying
a prior-list snapshot.

### 8.3 Prior decisions follow the card

Proposed, looked-up or searched cards (with deck named) attach earlier decisions in
that deck ("rejected at revision 14: too slow"). Forks inherit ancestors' history
labelled by deck (never flowing back). Re-proposing a rejected card must cite the
decision and what changed.

### 8.4 The review queue

Per-principal queue holds proposal/edit rulings and direct owner Paper edits (not
agent writes or Theorycrafted owner edits). `start_session` reports count,
`list_decisions` returns them, `mark_decisions_reviewed` clears them. `through`
clears only the anchor's deck/profile scope for that principal; explicit ID batches
validate every tenant first; foreign anchor/ID returns 404.

## 9. Checks

Deterministic SQL computed on request, never stored: count vs 100; singleton
violations (respecting basics/exceptions); colour identity; banned/illegal cards;
commander eligibility and partner pairing; slot targets; engine pieces (§6); curve,
land count and mana symbols; Companion (always **unverified**, needs rules eval).
Returned by `get_deck` and affecting writes. Judgement arrives as proposals,
memories or brief edits, never stored reports.

## 10. The agent interface

### 10.1 Transport and security

One process serves UI/API and stateless Streamable HTTP MCP via verified Actors and
the same capability layer (§17); official SDK v2 supports 2026-07-28 with stateless
2025 fallback. Host/Origin checks precede the SDK; proxy headers are trusted only
behind one explicit trusted ingress; local mode stays loopback. Only hosted
`GET /api/health` bypasses Host/Origin, returning `{ok, schema_version}` without
cookies, auth or tenant facts.

MCP requires a personal bearer or verified resource-bound OAuth token; URL labels
grant no identity, UI or amendment rights (§17.3). Missing/invalid creds return 401
with resource metadata (`invalid_token` on bad bearer). Hosted OAuth supports auth
code + S256 PKCE, consent, refresh rotation, CIMD and native/loopback-only DCR
(local mode has no OAuth endpoints). JWKS pins issuer, EdDSA signature, expiry,
`at+jwt` and exact resource audience; DPoP rejects; deleted identities and
disconnected grants fail before JWT expiry.

Cookies: HttpOnly, SameSite=Lax, Secure on HTTPS (loopback dev excepted); mutations
check same-origin CSRF. Hosted responses set CSP, nosniff, referrer, HSTS and
bounded rate limits (429 + `Retry-After`). Unreadable targets = 404; forbidden
readable actions = 403.

Each request logs once (aborted SSE = 499): request ID, principal/via/label, method,
redacted path/tool, status, duration. Hosted errors log only name/code/stack frames
(never messages, payloads, queries, headers, cookies, tokens or raw IPs); child
output is redacted; successful health probes are unlogged
([MCP auth](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization),
[pinned auth docs](https://github.com/better-auth/better-auth/tree/v1.7.13/docs/content/docs/plugins)).

### 10.2 Design principles

Every call names its deck (no server-side current deck). Few task-shaped tools keep
a **deterministic order** for prompt caching and honest annotations (read-only;
`delete_deck` destructive). Compact grouped text output; comparison/proposal tools
add `structuredContent` (stable IDs, quantities, evidence, prices); `get_deck`
`sections` bounds re-reads. **Writes return new state** (counts, slot deltas,
checks) and **errors say how to fix the call**.

### 10.3 Tools

`src/mcp/tools.ts` owns names, schemas and descriptions; names are public (see
Compatibility).

| Group | Tools |
| --- | --- |
| Orient | `start_session` (playbook, profile, global memories, roster, focus, unreviewed count, budget), `player_stats` (Paper only) |
| Read | `get_deck` (`sections`), `compare_decks`, `compare_deck_sources` (§10.6), `list_proposals`, `search_cards` (§4.2), `get_cards`, `list_decisions`, `search_memories`, `export_deck` (§12) |
| Write freely | `create_deck`, `rename_deck`, `delete_deck`, `fork_deck`, `edit_cards` (Theorycrafted), `define_slots`, `file_cards`, `record_ownership` (§10.6), `shortlist_cards`, `remember`, `revise_memory`, `mark_decisions_reviewed`, `assess_deck_power` |
| Propose | `propose_changes`, `propose_brief_edit`, `propose_profile_edit`, `propose_power_target`, `propose_document_changes` (§10.6), `revise_proposal` |

`create_deck` creates Theorycrafted (supplied thesis becomes a proposal).
**Owner-only actions** have no tool: ruling on proposals/edits, changing lifecycle,
importing over an existing deck, undo.

**Focus.** Most recently interacted visible deck/playtest tab (pointer-down,
key-down, window focus; never hover/scroll/visibility) owns per-user context,
heartbeating every 1m; stale at 3m, absent at 30m. Stale implicit writes fail so
the agent rereads and names the deck. Monotonic tab tokens let a tab clear only its
own context ([architecture](../packages/multiverse/web/ARCHITECTURE.md#responsive-composition-and-navigation)).

**Command contract.** UI domain writes and MCP mutations share one synchronous
transaction (one agent command = one Activity entry). Optional `expected_revision`
guards membership; optional opaque monotonic `expected_edit_version` also guards
organization, brief, target and deck metadata.

MCP `idempotency_key` and HTTP `Idempotency-Key` scope to user + verified credential
(not URL label): identical requests replay stored outcome for 24h without extra
writes/events; different args or expired keys fail. Receipts survive restarts, prune
lazily to tombstones and join export/deletion. Browser retries an interrupted domain
request once with the same key (except auth and once-shown token creation). SSE
names resource families and deck IDs; reconnects/unknown events invalidate all reads.
Request-local read reuse never outlives a write or request.

Proposal amendments create linked replacements; superseded/withdrawn work cannot be
ruled on; naming one document-group member covers the group. Changed membership/
document/engine bases need explicit owner stale acknowledgment and expected-revision
checks; prior payloads/decisions stay immutable.

### 10.4 The playbook

`src/mcp/playbook.ts` owns runtime agent rules; the optional
[method skill](../packages/deck-builder/skill/commander-deck-building/SKILL.md) adds
method. Server instructions stay ≤512 chars and direct clients to `start_session`,
which returns the full playbook. Validation lives below tools, never solely in prompts.

### 10.5 Linting what agents write

All stored agent prose (proposal reasons, memories, brief/profile edits, shortlist
notes) writes cards as `[[Card Name]]`. Every ref resolves exactly on write; one
unresolved name fails the call with suggestions.

### 10.6 Sourcing, ownership and proposal cleanup

The app computes overlaps, quantities, estimates and checks; agents supply deck
refs, explicit evidence and app-returned IDs/revisions (`check-agent-workflows.mjs`
in [browser regressions](../packages/deck-builder/AGENTS.md#browser-regressions)).

- **Sources.** `compare_deck_sources` takes target, all sources, filters and sort
  (excludes maybes, no revision guards, reads Archived). `shared_cards` and
  `remaining_cards` ignore filters; `remaining_cards` is not a shopping list;
  unpriced cards are excluded from estimates. `apply_source_tags: true` atomically
  adds `From <exact deck name>` to **all** shared target cards, requiring
  `expected_revision` and `expected_source_revisions` for every source. Source tags
  are additive history (reruns keep prior labels, unrelated tags and slots; renames
  leave them).
- **Ownership.** For owner-supplied evidence better than §5.5 tags,
  `record_ownership` on an editable deck takes `basis` and newest returned evidence
  ID (or null) as `expected_evidence_id`. Batches are atomic, one entry per card.
  Each statement replaces the whole claim (omitted quantities become unknown; history
  kept). `unowned` requires `quantity: 0`; available ≤ known owned.
- **Plans.** `propose_document_changes` groups thesis, engine (exact `get_deck`
  names) and power-target changes (never card changes) into one ruled group. Amend
  with the **complete** replacement via `revise_proposal` (`action: "amend"`, any
  member ID) or `supersedes` (omitted unaccepted items abandon); `revise_proposal`
  also withdraws. Agents revise only own pending work; retired edits show
  `withdrawn`/`superseded`, not rejection.

Evidence ledger, not a printing collection/reservation system: moving a card never
adjusts availability. Staleness counts every membership revision and compares stored
engine structure/text, not meaning. Archived decks reject cleanup, tagging and
evidence writes.

## 11. The app for people

Product hosts deck editing/review, Inbox, Memories, Activity, Profile and Settings;
SSE shows agent writes live. Layout never grants a capability.

### 11.1 Routes

Typed `href()` and server allowlist own routes and legacy hash-bookmark rewrites.
Sign-in returns are same-origin only; unknown pages and unreadable public targets
404. Link previews use permitted data (§18).

### 11.2 Phones

Below 720px, writes are limited to proposal accept/reject (item, group or all;
optional reason ≤500 chars) and cross-owner public-deck forks (owner's public page
hides self-fork); everything else needs a larger screen. Owners see real agent
attribution; public readers see generic attribution. Draft reasons persist until
committed and use desktop capabilities.

### 11.3 First run and tablet editor

Empty accounts ≥720px offer New deck, Import (previewed) and Try the sample deck.
Human-only `createDemo` is transactional and idempotent per user while its private
sample exists: uses installed facts, reports missing optional cards, fails on
missing commander, never overwrites content or writes profile, global memories or
ownership. Its writes use reserved label `sample-agent` without Activity; a real
client choosing that label becomes `sample-agent (connected)`. First-run "connected"
needs real agent writes, not tokens, reads or sample writes.

### 11.4 Visual identity

Only exact stored Scryfall art with known artist is admitted (fallback if missing).
Partner crops keep individual credits; public pages use public commander facts only;
account backdrops use shared server-resolved facts (no tenant data or browser
Scryfall calls). Stats use server analysis; fixed cost symbols and mana-source
copies keep separate denominators and are estimates, not available mana or casting odds.

## 12. Archidekt and Moxfield interop

Paste-only, one-way each way (no sync, URL fetch or Moxfield API).

- **Export:** Archidekt text (whole deck or filter, optional `Maybeboard` and
  categories; excludes pending additions; read-only).
- **Import:** Archidekt or Moxfield text; previews diff (cuts first) and applies as
  one log entry with one undo. `Commander` sets command zone; `Maybeboard`/`Sideboard`
  go to maybes (Moxfield companion set manually); attraction/sticker boards report
  and skip. Trailing Moxfield commander block applies only in export-shaped text
  (else preview warns). Bounds: 5,000 lines × 300 chars; hosted 20/min/account.
- **Known gap:** flavor-named printings ("The Ball") report unresolved, never guessed.

`src/deck/interop.ts` cites formats; [fixtures](../packages/deck-builder/AGENTS.md#focused-test-gate)
pin real Moxfield exports.

## 13–16. Guarantees, build order and verification

Exact resolution (§4.3), write-time linting (§10.5), server checks (§9), ingested
image URLs and the public allowlist (§18.3) prevent invented cards and agent
arithmetic. Nothing certifies external agent strategy/chat/Oracle reading, broader
connector interop, long-running workflows or human usability; past single-model
evals are not success-rate measurements. Gates:
[backend manual](../packages/deck-builder/AGENTS.md#focused-test-gate).

## 17. Accounts, modes and roles

### 17.1 Modes and users

Local: loopback, implicit UI user 1, no login. Hosted: requires public origin,
secret and complete provider pair; invalid mode fails startup. Shared card/job and
tenant tables share one SQLite file; every personal root carries principal ownership
inherited by children. Deck names are case-insensitively unique per user; profiles,
settings, focus and playtest sessions are per principal. Deleted users cannot sign in.

User 1 is the seeded, initially unclaimed owner/admin, linked transactionally only via an
explicit timing-safe claim code while `auth_id IS NULL`. Unset disables claims;
wrong/spent codes grant nothing; success disables the code and logs secret-free
removal steps. Other signups need an unused invite unless invites are off;
registration revalidates/consumes codes at linkage. Handles are unique
case-insensitive `[a-z0-9_-]{3,24}`, separate from display names, chosen at first
run. No password signup, implicit provider linking or first-arrival claim.

### 17.2 Actor and permissions

`src/actor.ts` owns Actor (`user_id`, `via: ui|agent`, attribution label, optional
verified token/OAuth-client identity). Ownership is a relation to the deck; every
tenant capability takes an explicit Actor. `requireDeck`/`requireDeckOwner`/
`requireSelf` enforce access below HTTP/MCP (404 missing/unreadable, 403 forbidden
on readable).

Owners control lifecycle, decisions, undo, import, deletion and sharing; human-only
actions also require UI (`via`, never labels). Agent rights follow §5.2; viewers
read by slug only (§18.3). Profile, memories, settings, focus, stats, inbox,
evidence and tokens are principal-scoped; lineage stops at unreadable/cross-owner
boundaries except public forks (§18.4).

### 17.3 Attribution, tokens and live updates

Principal/via/label sit beside compact legacy author strings (UI renders handle or
`handle via label`). System migration uses `via`, so an agent named `migration`
cannot spoof it. Verified token/client identity (not URL hints) binds pending-work
amendments; credential-less fixtures keep label identity.

Personal tokens: `dbk_` + 32 random bytes, SHA-256 hashed, prefix-indexed,
constant-time verified. UI-only creation shows secret once; lists hide secrets;
revocation applies next request; last-use throttles to 1/min. Legacy local
`agent-token` is a migration exception (import commits before private rename,
retries by hash, never revives revoked rows). Stdio shim never mints/rotates creds
and rejects secret argv.

SSE delivers only to the principal (resource families/deck IDs); global job events
carry no tenant data; no per-connection tenant state/cache.

### 17.4 Migrations

Ordered migrations validate identity, re-read schema under `BEGIN IMMEDIATE`, check
FKs before commit and roll back atomically (concurrent openers serialize). They
preserve content, IDs, sequences, attributions and proposal bases; FK failures
report bounded table/row/parent facts. Generated auth SQL shares the transaction.
Tests verify preservation across all personal tables and composite FKs.

### 17.5 Account lifecycle and hosted UI

Session bootstrap precedes private providers/SSE. Only hosted mode serves legal
pages with configured operator/contact values (never commit personal contact info).

UI-only export covers owned rows and Archidekt lists, excluding auth secrets.
Typed-handle-confirmed deletion atomically removes owned data, FTS, credentials,
sessions, providers and OAuth state without writing Activity. Foreign content and
spent invites keep non-login user-0 tombstone attribution and cleared labels (never
infer ownership from authorship or invite use). Last admin cannot delete itself.
Lifecycle inventory classifies every table/composite FK and fails closed on
unknowns. Admin actions recheck UI/admin; no impersonation.

### 17.6 Auth implementation

`src/app.ts`/`src/auth.ts` own sessions and OAuth with pinned deps. Auth SQL
(`src/migrations/auth-v12.sql`) regenerates offline in memory, never against
production or by auto-migration. Registration provisions identities atomically from
browser-bound revalidated invite/claim tickets; provider tokens are encrypted;
implicit linking is off. Shared reentrant SQLite gate reserves per query/transaction;
HTTP bodies (1 MiB, 10s) buffer first; no reservation spans auth handlers, MCP
streams, DNS or provider calls. CIMD fetches validate every DNS answer and pin one
IPv4-preferred address with original Host/SNI/TLS and no redirects (no unpinned
fallback).

### 17.7 OAuth consent, rate limits and disconnect

Consent verifies signed `oauth_query` (rejects expired/tampered) and shows full
redirect URI/host, CIMD identity host, loopback impersonation warning and
unverified-name notice for DCR. Anonymous DCR admits only native/loopback callbacks;
web connectors use CIMD. Metadata fetches bound concurrency, time, size and cache
(`src/cimd-transport.ts`).

Hosted startup rejects claim codes <32 chars or blank operator/contact. Rate limits
use X-Real-IP / rightmost XFF only behind the trusted proxy, else socket; IPv6
groups by `/64`; bounded LRUs isolate verified traffic (`src/ratelimit.ts`,
in-memory, one replica): code guesses 5/min/IP, OAuth exchange 240/min/client,
sign-in 20/min/IP.

Disconnect removes consent, tokens, codes and usage and sets a JWT issuance cutoff
that re-consent cannot undo (same-second grant may need retry). Unconsented DCR
expires after 1d; refresh rotation has 5s grace. Unused auth/session endpoints stay
off; no raw session-token browser API. Hashed assets cache 1y; HTML/auth/API/consent
are `no-store`.

## 18. Sharing

<a id="181-the-decision-v3-plan-d8-verbatim"></a>

### 18.1 Historical decision

v3 decision D8 is in Git; this section supersedes its tag copying and viewer
authorization. `accept_suggestions` has no setter.

### 18.2 Visibility

| | Who can read `/d/<slug>` | On `/u/<handle>` | Search engines |
| --- | --- | --- | --- |
| **Private** (default) | Owner only; 404 for others | No | `noindex` |
| **Unlisted** | Anyone with link | No | `noindex` |
| **Public** | Anyone | Yes | Indexable |

- Slugs: 10 base62 chars from `crypto.randomInt`, assigned on first leave from
  private, globally unique and permanent (re-sharing restores the link).
- Unlisted slugs are capability URLs excluded from logs (`/d/:value`, `/u/:value`,
  `/api/public/decks/:value`; sessionless requests log `anonymous` with no address).
- `setVisibility`, `setPublishDecisions` and `hideLogEntry` require
  `requireDeckOwner` + `requireUi` (no agent can publish) and work on Archived decks.

### 18.3 Who reads what

Numeric IDs are owner-only everywhere. Viewers (signed-in nonowners, their agents or
anonymous) read by slug via `requireViewableDeck` (private = 404). `publicDeckState`
constructs `PublicDeckState` explicitly, never trimming an owner composite; owner
slug previews show the exact same projection.

| Public field | Allowed content |
| --- | --- |
| deck | Name/slug, owner handle/display, commanders, identity/category/visibility (no ID/revision) |
| parent | Live public parent handle/name/link; unlisted parent handle/name only; absent if private/gone |
| cards | Visible list incl. maybes, stored facts/quantity/role/slots; empty `maybe_note` and `tag_ids` |
| slots/tags | Slots/targets; tags always empty |
| brief/engines | Thesis/constraints; engine names/descriptions/pieces/presence |
| checks | Ordinary checks, excluding `power_*` findings that could disclose agent assessments |
| power | Target and newest owner-UI assessment only (profile/evidence/confidence/notes/mapping/staleness; no attribution) |
| price/computed.cost | Viewer-resolved estimate/currency/store/date/Scryfall and distinct unpriced count |
| decisions | Only when published: newest 100 nonhidden entries, generated summary, reason/time/cards, generic owner/agent attribution |
| computed/tokens | Server counts/curve/pips/slot deltas ignoring pending; token producers from visible membership only |

Never expose memories, proposals/pending edits, private notes/tags/ownership
evidence, Activity, owner pricing prefs, agent identities, proposal/edit IDs or
private numeric IDs/revisions. Decision summaries are generated, not stored free
text; hidden-entry undo stays hidden; parent snapshots never override live privacy.
Tests assert exact projection keys across actors and visibility.

### 18.4 Forks across owners

`forkDeck` takes an owned deck ID or `{ slug }` for a viewable deck. Cross-owner
forks of unlisted/public decks copy only the list (maybes without notes), slots with
targets/assignments, thesis, constraints and engines — never tags (`Have` is
ownership evidence), memories, ownership evidence, power target/assessments,
proposals, playtest state or log entries — into a private Theorycrafted deck with
one source-naming log entry and snapshotted `parent_owner_handle`, `parent_slug` and
`parent_name` (never the other user's ID), surviving privacy changes, renames and
deletion (`deleted_account/a deleted deck`). `compareDecks` accepts `{ slug }`
(name/slug without ID/revision); a cross-owner fork compares against its parent while
viewable and says so otherwise.

### 18.5 Pages

`/d/<slug>` uses the shared read-only composition (also owner phones): list,
brief/engines, checks, target/owner assessment, estimate and optional published
history. Anyone may copy/export; signed-in users may fork/compare. Public shells
omit private providers, focus reporting and decision hotkeys.

`/u/<handle>` lists display name and public decks; unknown/deleted users or users
without public decks 404 (no handle probing). Title/OpenGraph previews use only
permitted commander, identity, bracket/owner and credited art. Public initial JS
budget: 110,000 gzip bytes.

### 18.6 Without an account

In hosted mode without a session, `GET /api/public/decks/:slug`, `/export`,
`GET /api/public/users/:handle`, deckless `/api/search`, `/api/resolve` and
`/api/cards/:id/table` use per-IP `unauthenticated` (D13); anonymous search adds
`anonymous_search` (30/min/IP, `/64` IPv6). Search bounds: 256 chars / 30 terms
anonymously, 600 / 50 signed in, ≤20 nesting levels (over bound or SQLite complexity
= 400). Deck-named search requires owner. All other APIs return 401; forking and
comparing require a session.

### 18.7 Agents

`get_deck` accepts a slug or `/d/<slug>` for viewable decks, returning only
`PublicDeckState` headed "Public deck owned by <handle>; read-only". `compare_decks`
accepts a slug as `other` and `fork_deck` as `deck`; other tools treat slugs as
unknown and name the shared-deck tools. `start_session` reports public/unlisted
counts. Playbook states shared decks are read-only, forks start without memories/
decisions, and agents cannot change visibility.

## 19. Unified product shell and game setup

One account hosts deck building and game setup; Commander legality and product
sign-in grant no launch authority. Multiverse owns
[game launch](../packages/multiverse/web/ARCHITECTURE.md#game-launch).

## Compatibility and product ownership

Public compatibility (v3 D19): never drop other users' data. MCP tools, shared URLs
and token formats evolve additively or via explicit deprecation; migrations
preserve/backfill content; internals may be rewritten. Ownership follows
[application boundaries](../packages/multiverse/web/ARCHITECTURE.md#application-boundaries).
