# Game client contracts

Kind: Contract.

`packages/game/web` owns generated-protocol decision/session adapters and a
standalone harness over a qualified capture; Rust host/core own admission, legality,
visibility and durable execution. Product sign-in grants no Rust seat. See
[game manual](../packages/game/AGENTS.md#boundaries) for layering and setup, and
[game launch](../packages/multiverse/web/ARCHITECTURE.md#game-launch) for product gates.

## Scope

The standalone app imports an operator-issued single-seat file; product
`@multiverse/game/session` uses the same router-free table with an Actor-authorized
file. The table renders the acting seat's decision and submits indices from its
candidate table. Launch requires deck admission, private provisioning and three
owned automated seats; unsupported automation pauses.

## Package, privacy and presentation boundaries

Core-observed current characteristics override printed reference values. Metadata is
offline-produced from exact archived source with catalog/printing/face/source hashes;
compiler source-to-ability labels are a separate producer gate. No Oracle heuristics,
card-name dispatch, image API lookup or turn-time source fetch.

Exact stored Scryfall printings illustrate captured fixtures and public battlefield,
command and stack cards, without referrer. When the host supplies an own-origin
image route (`cardImages`; product uses authenticated `/api/card-images`, fetching
only exact `cards.scryfall.io` paths with no viewer details upstream), every visible
live zone—private hand included—uses it. Otherwise private live cards and
unavailable printings show source-backed text and observed characteristics. Invalid
metadata hash/schema blocks as a protocol error, never fallback success. Never
fabricate source labels, X meaning, mode labels, payment intent or clocks from wire
syntax. No service worker/private cache, URL secrets, telemetry of private
projections, trusted snapshots, seeds, receipts or other seats' history.

## Authorization, reads and ownership

Import one schema-validated bootstrap via the file picker; it must match configured
numeric loopback origin, resume viewer, match, protocol, engine/server builds and
catalog. Capability stays in memory only (refresh requires reimport). Never derive
identity from URL labels, let an imported file pick a proxy target, or persist
bearer tokens.

Acquire the exclusive Web Lock before every session network/journal op (no forced
takeover, secret broadcast or fallback ownership). The single read owner manages
cursor/recovery and retains the last Observation/token across lifecycle-only pages.
Changed generation/seat/identity invalidates async completions, drafts and effects
before I/O. Reads use bounded backoff; 429 may apply an auth-local `Retry-After`
capped at 60s (aborted on stop); only a successful post-cooldown stream read renews
the rate-limit budget. Failed/partial bodies stay uncertain. Recovery verifies
manifest and metadata, keeping completed stages across hinted 429s within one auth.

## Durable command journal

Capture the **original complete `CommandContext`** when a draft starts: binding
(origin/match/seat/engine/server/catalog/protocol), incarnation, revision and token.
Human completion carries that exact context; never re-stamp an old selection after
refresh, rejection or decision replacement. Duplicate/stale/unbound intents have no
effect; UI draft cancel is not server cancel, Undo, concession or a new command.

SDK `prepareCommand` produces a detached frozen validated envelope/body pair;
`parsePreparedCommand` recovers exact original bytes; `submitExact` sends once.
Persist `{version, binding, exactBody}` in IndexedDB; only transaction **complete**
with strict durability authorizes send. Never store credentials, full observations
or redundant envelopes.

IndexedDB `multiverse-command-journal` v1 has one `commands` store keyed by
`[origin, match, seat]` (deliberately excluding build/catalog so incompatible
unresolved work blocks replacement before build matching). Atomic insert checks key
and total count across tabs. Limits: 64 unresolved records, 65,536 UTF-8 bytes per
command (4 MiB body budget + bounded overhead), 512-char binding fields, 3s
open/transaction timeout. Denied/blocked/quota/corrupt/unsupported storage fails
closed without resetting or evicting unresolved work; late opens close.

| Authoritative disposition | Journal behavior |
| --- | --- |
| Accepted / execution pending | Retain unresolved slot |
| `consumed_by_rules` | Resolve consumed |
| `discarded_by_departure` | Resolve departure-discarded |
| Cancelled / definitive cancelled rejection | Resolve cancelled |
| Other definitive rejection | Resolve rejected with public enum |
| Missing status / abort / timeout / transport or decode failure | Retain uncertainty; only exact original replay allowed |

Server cancellation targets a queued command; an accepted cancel response may repeat
prior acceptance and does not itself clear uncertainty. Terminal deletion compares
the full original binding/body transactionally. Before new intent, obtain a coherent
resume started after resolution (failed refresh keeps the gate) and advance
incarnation even if token/revision match. Fence every completion/effect across
subscriber cleanup, stop, StrictMode and seat replacement.

Each authorization gets four automatic status/replay attempts driven only by
successful reads (which do not renew the budget); afterward explicit retry checks
status/replays once. Refresh scans rather than fabricating replacement. Browser
command effects have a 30s headers/body deadline. Local stop, missing rows, changed
view or incompatible build never clear ambiguity. The SDK owns no journal/retry policy.

## Decision controls

### Core action discovery

Protocol 2 embeds a decision in the acting seat's observation; priority beginnings
and payment sources arrive with their token
([formats.rs](../packages/game-engine/crates/core/src/formats.rs)). Candidate
indices are decision-local; object handles identify visible cards; answers carry
only indices or exact amounts. Parallel decision-context candidate labels never
embed handles; an optional `source` names the permitted source card (`oracle_id`,
plus `object` when visible).

| Shape | Control and answer |
| --- | --- |
| Pick | Choose from each slot's allowed indices respecting count, repeat policy and joint rules |
| Order | Select and order allowed count of distinct items |
| Distribute | Assign exact decimal quantities meeting bounds, total and gates |
| Number | Enter exact decimal quantity within bounds |
| Pay | Activate an offered source, finish production, or allocate exact price from pool (or use payment advice) |

Confirmation uses the command journal with captured context; replacing the decision
invalidates its indices; the host validates the complete answer.

Live table interaction rules:
- Renders on shared `game-ui` (viewer's seat acts). Plain-choice/target picks (no
  subject) light their table candidates; clicking picks or fills the next slot
  allowed by repeat/joint rules; each drafted pick has a remove chip. Bare Space
  with table focus passes/confirms (never from page, modified key or open dialog).
- Off-table candidates (pile cards, player choices) appear as prompt-bar buttons.
  Candidates with `source` (trigger, replacement, additional cost, mana ability)
  light their source object (stack card via entry alias) and show its name/image
  beside the text; multiple candidates on one card pick by index from the bar.
  `Order` (trigger placement) drafts by clicking sources in order, then confirms.
  Resolved table objects keep their own image rules (face-down shows no art);
  indistinguishable sourceless choices use the compact form.
- Target slots use spec names and permitted `decision_context.source` labels.
  Subject picks (attackers/blockers) pair by clicking subject then `allowed`
  partner, shown as attack arrows and block badges. Client enforces only supplied
  counts/joint rules, never legality.
- Phase stops and yields answer offered priority with its offered pass, judged on
  that decision's view (step, stack, turn). A token passes at most once; refused
  pass returns control; every observation expires ended yields. Stops are a
  per-account browser preference (in-memory standalone), never journaled/sent. Untap
  has no priority; cleanup always stops even under a yield.
- During mana payment, offered `activate_mana` sources light their objects for click
  activation; other sources and finish answers stay in the bar. The client fetches
  `paymentAdvice` for current token/revision (aborted on change), previewing a
  `plan` (with pool) or `answer` (`none` stays manual). Confirmed auto-pay starts
  only at that token/revision, sending one answer per decision while verifying each
  planned source/ability/color pick is offered and pool matches `pool_after`, then
  following core's advice until cast. Any mismatch, refusal, ineffective answer,
  failed read, other seat's decision or Stop hands back payment with a note; only
  Stop is offered while running.
- Other shapes use the compact action-row form above the hand (names/permitted
  images, not handles; numbers name their source). Keep core's exact quantities and
  supplied characteristics/targets/X/modes. Graveyards list public handles bottom to
  top (last = top card).

## Native delivery and operator procedure

`GET /client-config.json` is Rust-generated public no-store origin config.
Authenticated presentation descriptors pin catalog/schema/producer/artifact hashes;
public `/presentation/<sha256>.json` serves immutable prevalidated bytes
(`packages/game-server/tools/presentation.schema.json`). SDK verifies bounded strict
JSON, digest, catalog and face identity (404 = missing metadata; corruption stops).
Operators pin `artifacts.json`; product lifecycle caches the SDK's Node-only
`./presentation-producer` output per native session, omitting the native bearer on
scoped artifact GET only behind pre/post-I/O Actor ownership and identity checks.

Native `serve-client` requires numeric loopback, exact Host, absent/matching Origin
and non-cross-site Fetch Metadata (no CORS); Vite enforces the same before proxying
to `MTG_CLIENT_UPSTREAM`. Proxy admits only reviewed reads, submissions, execution
status, queued-command cancellation and payment advice; bootstrap cannot alter this.

Public responses set nosniff, no-referrer, frame denial and restrictive CSP (self
scripts/styles/fonts/connections; self + `cards.scryfall.io` images; no unsafe-inline/eval,
base, objects, frames, forms or workers). Export allowlist: `index.html` and
single-level `assets/` JS/CSS/WOFF2/PNG/WebP/JPEG only (no symlinks, nonregular
files, source maps, SVG or secrets). Limits: 128 files, 16 MiB/file, 64 MiB total,
4 MiB metadata, 4 KiB descriptor/config. Bundle, registry and presentation roots must
not overlap. Unknown SPA paths 404; reject encoded/dot/backslash/absolute paths and
static queries.

Native owner builds exact server and `provision_client` under its Cargo lock, then
exports `schema`, `bootstrap-schema`, `client-config-schema`, `native-info` (client/SDK
commands never invoke Cargo). From root:

```sh
sh scripts/engine-env.sh node packages/game-server/tools/client-artifacts.ts \
  packages/game-engine/tests/fixtures/expected-match-ir.json \
  /absolute/protocol.schema.json /absolute/new-presentation
sh scripts/engine-env.sh node packages/game-server/tools/export-client.ts \
  /absolute/client/dist /absolute/new-public-bundle \
  index.html assets/EXACT.js assets/EXACT.css
/absolute/provision_client /absolute/NEW_REGISTRY /absolute/NEW_PRIVATE_EXPORT_DIR http://127.0.0.1:18741
/absolute/mtg-server serve-client /absolute/NEW_REGISTRY 127.0.0.1:18741 \
  /absolute/new-public-bundle BUNDLE_SHA256 \
  /absolute/new-presentation ARTIFACT_MANIFEST_SHA256
```

Use actual filenames/digests and a **new 0700 private parent** for registry and 0600
seat files. `provision_client` starts no bots, refuses existing paths and prints no
capabilities (existing matches use `export-seat`). Stop owned hosts and verify
released ports. Qualifies no lobby, account seat or full game.

## Qualification

[Game manual](../packages/game/AGENTS.md#setup-and-checks) owns commands.
Authenticated tests disable traces, HAR, video and auto screenshots; receipts record
public IDs/counts, browser versions, exact source/schema/build hashes, failed
attempts and omissions. [`sdk-qualification.json`](../packages/game/sdk-qualification.json)
pins current native build and schema hashes. Product launch needs a hosted browser
proof matching consumer and native identity; later hosts/producers/consumers need
fresh proof. Past proofs live in Git.
