# Game client contracts

Kind: Contract.

`packages/game/web` owns generated-protocol decision/session adapters and a
standalone harness over a qualified capture; Rust host/core own admission, legality,
visibility and durable execution. Product sign-in does not grant a Rust seat. See
the [package manual](../packages/game/AGENTS.md#boundaries) for layering,
[application launch gates](../packages/multiverse/web/ARCHITECTURE.md#game-launch)
and [client setup](../packages/game/README.md).

## Scope

The standalone app imports an operator-issued single-seat file; product
`@multiverse/game/session` uses the same router-free table with an
Actor-authorized file. The table renders the acting seat's decision and submits
indices from its candidate table. Launch requires deck admission, private
provisioning and three owned automated seats; unsupported automation pauses.

## Package, privacy and presentation boundaries

Core-observed current characteristics override printed reference values. Metadata
is offline-produced from exact archived source with catalog/printing/face/source
hashes; compiler source-to-ability labels are a separate producer gate. No Oracle
heuristics, card-name dispatch, image API lookup or turn-time source fetch.
Exact stored Scryfall printings illustrate the captured fixtures and public
battlefield, command and stack cards, without referrer. When the host supplies
an own-origin image route (`cardImages`; the product uses deck-builder's
authenticated `/api/card-images`, which fetches only exact `cards.scryfall.io`
card paths and sends nothing about the viewer upstream), every live zone a seat
sees, private hand included, uses it. Without one, private live cards and
unavailable printings use source-backed text and observed characteristics. Invalid
metadata hash/schema is a blocking protocol error, never fallback success. Never
fabricate source labels, X meaning, mode labels, payment intent or clocks from wire
syntax. No service worker/private cache, URL secrets, telemetry of private
projections, trusted snapshots, seeds, receipts or other seats' history.

## Authorization, reads and ownership

Import exactly one generated-schema-validated bootstrap through the file picker. It
must match the configured canonical numeric loopback origin, resume viewer, match,
protocol, engine/server builds and catalog. Capability stays only in memory;
refresh requires reimport. Never derive identity from URL labels, let an imported
file select a proxy target, or persist bearer tokens.

Acquire the exclusive Web Lock before every session network/journal operation; no
forced takeover, secret broadcasting or fallback ownership. The single read owner
controls cursor and recovery and keeps the last Observation/token across
lifecycle-only pages. A changed generation/seat/identity invalidates all asynchronous completions, drafts and effects before I/O.
Reads use bounded backoff; a 429 may extend the wait by an authorization-local
`Retry-After` hint capped at 60 seconds and aborted on stop. Only a successful
stream read after cooldown renews the rate-limit retry budget. Failed or partial
bodies stay uncertain. Recovery verifies manifest and metadata, keeping completed
stages across hinted 429s within one authorization.

## Durable command journal

Capture the **original complete CommandContext** when a draft starts: binding
(origin/match/seat/engine/server/catalog/protocol), incarnation, revision and token.
Human completion carries that context; never stamp an old selection with a fresh
context after refresh, rejection or decision replacement. Duplicate/stale/unbound
intents have no effects. UI draft cancellation is not server cancellation, Undo,
concession or a new command.

SDK `prepareCommand` creates a detached frozen validated envelope/body pair;
`parsePreparedCommand` recovers strict original bytes; `submitExact` sends once.
Persist `{version,binding,exactBody}` (original serialization) in IndexedDB; only
transaction **complete** with strict durability authorizes send. No credential, full
observation or redundant envelope is stored.

Database `multiverse-command-journal` version 1 has one `commands` store keyed by
JSON tuple `[server origin, match, seat]`, deliberately excluding build/catalog:
scan that seat before current-build matching so incompatible unresolved work blocks
replacement. Atomic insertion checks key and total count across tabs. Limits: 64
unresolved records, 65,536 UTF-8 bytes per command (4 MiB body budget plus bounded
overhead), 512-character binding fields, three-second open/transaction timeout.
Denied/blocked/quota/corrupt/unsupported storage fails closed and never resets or
evicts unresolved work. Late opens close.

| Authoritative disposition | Journal behavior |
| --- | --- |
| Submission accepted / execution pending | Retain unresolved slot |
| Execution consumed_by_rules | Resolve consumed |
| Execution discarded_by_departure | Resolve departure-discarded |
| Execution cancelled / definitive cancelled rejection | Resolve cancelled |
| Other definitive rejection | Resolve rejected with public enum |
| Missing status / abort / timeout / transport or decode failure | Retain uncertainty; only exact original replay is permitted |

Cancellation concerns a queued server command; an accepted cancellation response
may repeat earlier acceptance and does not by itself clear uncertainty. Terminal
deletion compares the entire original binding/body transactionally. Before new
intent, obtain a coherent resume started after resolution; a failed refresh keeps
the gate. Advance controller incarnation even if token/revision are equal. Every
completion/effect is fenced, including synchronous subscriber cleanup during
persistence/send/rejection and stop/StrictMode/seat replacement.

Each command authorization gets four automatic status/replay opportunities, driven
only by successful reads (which do not renew the budget); afterwards explicit retry
checks status/replays the same body once. Refresh scans rather than manufacturing
replacement. Browser command effects have a 30-second headers/body deadline. Local
stop, missing rows, changed view or incompatible build are not terminal and never
erase ambiguity. The SDK itself has no journal/retry policy.

## Decision controls

### Core action discovery

Protocol 2 embeds a decision in the acting seat's observation. Priority
beginnings and payment sources arrive in the same observation as their token.
The active engine format is defined in [formats.rs](../packages/game-engine/crates/core/src/formats.rs).
Candidate indices are local to that decision; a seat's object handles can identify
visible cards. An answer carries only indices or exact amounts. Candidate labels
in the parallel decision context describe candidates and never contain a handle;
a label's optional `source` names the permitted source card (`oracle_id`, and
`object` where the viewer has a handle).

| Shape | Control and answer |
| --- | --- |
| Pick | Choose from each slot's allowed candidate indices. Enforce its count, repeat policy and joint rules across slots. |
| Order | Select and order the allowed number of distinct listed items. |
| Distribute | Assign exact decimal quantities to the supplied buckets, satisfying their bounds, total and gates. |
| Number | Enter an exact decimal quantity within the supplied bounds. |
| Pay | Activate an offered source or finish the production step. At the spending step, allocate the exact price from the available pool. Payment advice (below) may propose either. |

Confirmation goes through the durable command journal with the captured context;
replacing the decision invalidates its indices. The host validates the complete answer.

The live game renders on the shared game-ui table, which only the viewer's seat
acts on. A pick whose slots are plain choices or targets (no subject) lights
exactly its candidates on the table; a click chooses one, or fills the next slot
the supplied repeat policy and joint rules allow, and each drafted pick has its
own remove chip. A bare Space with focus in the table passes or confirms; never
from the page, a modified key or an open dialog. Candidates no click on the
visible table reaches (pile cards, players' choices) become prompt-bar buttons;
a candidate with a `source` (trigger, replacement, additional cost, mana
ability) lights its source object (a spell's stack card through its entry
alias) and shows that card's name and image beside its text, so identical texts
on different objects stay apart. Several candidates on one card are chosen by
index from the bar. An `order` (trigger placement) is drafted by clicking the
sources in order, then confirmed. A resolved table object keeps its own image
decision, so a face-down source shows no printed art. Choices that
would still read the same, such as identical texts without a source, use the
compact form. Target slots are named per spec and labelled from permitted
`decision_context.source` text. A pick whose every slot has a `subject`
(attackers, blockers) pairs by clicking the subject, then an `allowed` partner;
pairs show on the table as attack arrows and block badges. The client checks only
the supplied counts and joint rules, never legality. Phase stops and yields
answer an offered priority decision with its offered pass, judged on that
decision's view (step, stack, turn), and nothing else. A token passes at most
once; a refused pass returns the decision to the player, and every observation
expires yields whose condition ended. Stops are a per-account browser
preference (the standalone table keeps them in memory), never journaled or
sent. Untap has no priority and cleanup always stops, even under a yield. Paying
a spell's mana, offered `activate_mana` sources light their objects and a click
activates one; other sources and finishing answers stay in the bar. The client
reads `paymentAdvice` for the current token and revision (aborted on change) and
previews a `plan` with its pool before spending, or an `answer`; `none` leaves
manual payment. Auto-pay starts only at the confirmed token and revision, then
sends one answer per decision, checking each planned source, ability and
color pick is offered and the pool matches `pool_after`, then follows core's
advised answers until the spell is cast. A mismatch, refused or ineffective
answer, failed read, other player's decision or Stop returns payment with a
note; while running, only Stop is offered. Other shapes use the compact form in the action row above the hand, labelled with names
and permitted images rather than handles; a number names its source. Display keeps core's exact quantities and
states only supplied characteristics, targets, X and modes. Each player's
graveyard lists public handles bottom to top. The last handle names the top card.

## Native delivery and operator procedure

`GET /client-config.json` is Rust-generated public no-store origin configuration.
Authenticated presentation descriptors pin catalog/schema/producer/artifact hashes;
public `/presentation/<sha256>.json` serves immutable prevalidated bytes (schema:
`packages/game-server/tools/presentation.schema.json`). The SDK verifies bounded
strict JSON, digest, catalog and face identity; 404 is missing metadata, corruption
stops. The operator pins `artifacts.json`. Product lifecycle instead caches the
SDK's Node-only `./presentation-producer` output per native session; its scoped
artifact GET omits the native bearer only behind Actor ownership and identity
checks before and after I/O.

Native `serve-client` requires numeric loopback, exact Host, absent or matching
Origin and non-cross-site Fetch Metadata; no CORS. Vite enforces the same boundary
before forwarding to explicit `MTG_CLIENT_UPSTREAM`. The proxy admits reviewed read
routes, submissions, execution status, queued-command cancellation and payment advice only;
bootstrap cannot change this mapping.

Public responses enforce nosniff/no-referrer/frame denial and restrictive CSP:
self scripts/styles/fonts/connections, self plus stored `cards.scryfall.io` images;
no unsafe-eval/inline, base, objects, frames, forms or workers. Export allowlist:
index and single-level assets JS/CSS/WOFF2/PNG/WebP/JPEG only; no symlinks,
nonregular files, source maps, SVG or secrets. Limits: 128 files, 16 MiB/file,
64 MiB total, metadata 4 MiB, descriptor/config 4 KiB. Bundle/registry/presentation
roots must not overlap. Unknown SPA paths 404; reject encoded/dot/backslash/absolute
paths and static artifact queries.

A native owner builds exact server and `provision_client` under its target's Cargo
lock, then exports `schema`, `bootstrap-schema`, `client-config-schema`,
`native-info`. Client/SDK commands never invoke Cargo. From root:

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

Use actual exported filenames/digests and a **new 0700 private parent** for the
registry and 0600 single-seat files. The provisioner starts no bots, refuses
existing paths and prints no capabilities; existing matches use `export-seat`.
Stop owned hosts and verify released ports. This qualifies no lobby, account seat
or full game.

## Qualification

The [client README](../packages/game/README.md) owns commands. Authenticated
tests disable traces, HAR, video and automatic screenshots; receipts hold public
identities and counts, browser versions, exact source/schema/build hashes, failed
attempts and omissions. [`sdk-qualification.json`](../packages/game/sdk-qualification.json)
owns the current native build and schema pins. Product launch requires a hosted
browser proof for the same consumer and native identity; evidence binds the exact
producer, source and schema, so later hosts, producers or consumers need fresh
proof. Past proofs live in Git history.
