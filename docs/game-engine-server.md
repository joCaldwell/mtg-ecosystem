# Local Rust hosting contract

Kind: Contract.

The finite local Rust host: admission, lifecycle, protocol, durability, recovery
and limits. [Client contracts](game-client.md) own browser assets, bootstrap and
opening scope; deployment, lobby/matchmaking and account-to-seat provisioning are
out of scope.

## Hosted profiles

`commander-foundations-v1` is the reviewed hosted profile: admission checks
reviewed Hosting capabilities, the whole pod, catalog and build identities (never
profile-specific rules). Other headless pools are not implicitly hosted; search
is a separate native consumer. Public attachments, grants, counters and tokens
project visibly; hands, libraries and search choices stay viewer-private. SDK
completion policies use only seat observations and public manifest/catalog (not
browser controls or strategic proof).

Capacity, clock, storage, query and publication limits pause hosting coherently—
never becoming a loss, concession, draw or other Magic outcome, and never
relaxing [limits](#hosting-limits-and-clocks) or admission.

## Read-only product admission

`mtg-server admit-client` reads at most 65,536 bytes of strict duplicate-aware
JSON on stdin and writes one JSON result. Version 1 accepts only
`operation: "admit"`, `profile`, `engine_build_id`, `server_build_id`,
`catalog_sha256` and `deck` (`commander` plus unique `{oracle_id,count}` rows;
commander counts toward 100). Source/catalog lookup uses the embedded reviewed
profile; caller-supplied paths, seeds, names and source hashes grant nothing.

It verifies both executable identities, exact catalog, reviewed Hosting
capabilities and four-seat admission against the profile's other three default
decks. Returns `status: "admitted"` (version, identities, canonical normalized
deck) or `status: "rejected"` (version, reason `identity`|`profile`|`deck`,
bounded public detail). Malformed input fails without echoing bytes. Creates no
game, credential or consumer.

## Product native lifecycle

`mtg-server lifecycle ROOT` reads one bounded strict v1 binding line on stdin and
keeps stdin open as its lifetime lease. The binding holds game ID, operation
generation, profile/build/catalog pins, immutable Oracle deck + product digest,
and canonical numeric loopback human origin. Binding and randomly seeded
four-deck config persist before registration; recovery requires bindings, all
four decks and registry metadata to agree, failing closed on ambiguous partial
registration rather than creating a replacement.

Each game owns one private offline registry and bounded local server under
standard worker limits. The generated worker unit records durably before spawn;
stop/join verifies it inactive with an empty resource group (even after uncertain
startup or parent death), and explicit recovery quiesces it before replacement
(no hidden broker replacements or shared hot registration).

EOF or stop cancels startup or pauses running execution, shuts down the host and
joins the worker owner. Only a lifecycle-issued operator pause authorizes
automatic lifetime recovery; clock/resource faults never refill limits.
`lifecycle-stop ROOT` advances the durable generation before awaiting the
exclusive owner lease (failing stale ensure generations); `lifecycle-join ROOT`
waits after an already-written fence; EOF does not advance generation. Explicit
recovery may own the new generation of the same immutable match. Registry,
bindings, single-seat files, operator capabilities and journals stay host-private
(`0700`/`0600`) and are never served as assets. A persisted human decision token
anchors a stable wait timestamp; status exports only that timestamp and the
native typed outcome.

`lifecycle-profile PROFILE` reports exact executable pins and reviewed public pod
without provisioning. The product runs three separately leased SDK processes,
each with one seat capability and durable exact-command journal; their finite
foundations pass/draw policy stops on unsupported decisions. Attachments keep
separate admission and no automated-launch qualification.
[Product launch](../packages/multiverse/web/ARCHITECTURE.md#game-launch) owns
Actor auth, scoped proxy and browser gates.

## Protocol authority and private streams

[`protocol::ROUTES`](../packages/game-server/src/protocol.rs) defines protocol
version and routes. The acting seat receives `Decision<Viewer>` inside its
observation with ordered candidates and selection constraints; answers supply the
token and core `Answer` (candidate indices for that token). Validated inputs
retain selections across queued departures. Priority and payment need one
authenticated observation read. Rust exports Draft-07 schemas for SDK
declarations and standalone validators.

Transport counters are canonical bounded `u64` decimal strings; core quantities
are exact signed decimal strings; numeric core fields fit JS exact integers
(enforced by schema and publication checks).

Commands are at most 65,536 bytes. Strict raw JSON rejects duplicate keys,
invalid Unicode/scalars, excessive nesting, aliases and imprecise numeric
spellings before typed decoding. No caller-selected seat; bearer capabilities
travel only in `Authorization` headers ([SDK contract](../packages/game-server/sdk/AGENTS.md)).

Each authenticated seat has its own revisioned stream. Pages hold at most 32
entries in cursor order (`next` = last included cursor, or supplied cursor if
empty; future cursors reject). Long polls wait at most 20 s, one admitted poll
per seat. Command expected revision is the latest own-stream cursor including
lifecycle entries; clients retain latest `Observation`/token across
lifecycle-only pages.

Payment advice is a read-only POST bound to the seat's current revision and
decision token (committed observation + match catalog; admission independent of
resume; stale quote returns `409`). Supported quotes yield an activation preview
or exact next answer; every action still requires an ordinary command.

Public streams carry permitted projections, host statuses and actual outcomes.
The public manifest binds profile, rules, catalog, starting player and four open
decklists, omitting secrets, seeds, private fingerprints, raw State/IDs,
snapshots, query receipts and other seats' histories. Command acceptance is
separate from core consumption (`Pending`, `ConsumedByRules`,
`DiscardedByDeparture`, or durable `Cancelled`/`Rejected`).

## Durable ownership and retries

One worker owns one private match directory, exclusive OS lock and SQLite writer
(`WAL`, `synchronous=FULL`, foreign keys, bounded size, generation fencing).
After verified `Ready`, the broker serves `Resume` outside worker IPC via a
read-only connection and fresh committed snapshot, fenced by generation/bootstrap,
private-file identity and process liveness; fatal replies, stop and recovery
revoke access until a new `Ready`. Directories are `0700`, private files `0600`;
private parents must pre-exist durably and creation syncs parent. Trust model:
owning OS user, excluding concurrent same-UID tampering.

Each SQLite transaction binds the private operation record, immutable command
result, execution updates, per-seat outbox and durable head; only commit permits
live `Game` install and ack. Generation and expected-head checks reject stale
writers. Private DTOs use duplicate-aware raw decoding and exact typed round
trips so unknown nested fields cannot vanish.

Idempotency is scoped to `(match, seat, command_id)` and checked before
stale-view validation: exact retries return the original immutable result;
changed bodies conflict. Uncertain RPCs never auto-resend; clients may retry the
exact original ID/body. Cancellation removes only a known unsent queued call with
a durable tombstone and never undoes an accepted core input.

Registration binds match ID and actual prepared engine/catalog/private profile
before `Ready` (including across restarts; copying another worker tree cannot
satisfy it, and pins never become public IDs). One global OS lock fences
registry, serving and offline create/rotate/revoke admin. Staged worker creation
closes, syncs and atomically renames before publication. OS-random capabilities
issue once via protected output; credential files store purpose/match-separated
verifier hashes compared in constant time. Rotation/revocation require stopping
the supervisor and apply on restart.

## Exact recovery and history costs

Private `checkpoint0` and bootstrap are bounded artifacts; worker bootstrap and
records use version 3. Recovery proves actual build/catalog/profile/match
identity and full State hash, then re-executes every recorded operation—verifying
advance budget/return, processed input facts, sequence, boundaries, before-hash
chain, clocks/readiness, publication content/cursors, command results and
execution dispositions, with global tail checks rejecting orphan records,
commands, executions or outbox rows. Generic replay never replaces exact recovery.

Parallel after-State hashing still proves every record's full hash; neither
Worker nor `Ready` escapes before all hashes, joins and ledger proofs pass
(thread errors or mismatches fail closed). Remembered views memoize canonical
JSON bytes (unserialized, invalidated before mutation, equality-neutral); every
history byte still enters each State SHA. Memory measurements include memos,
forks, digest skeletons and host buffers. Full snapshots materialize JSON (no
streaming-checkpoint claim).

Preserve the original executable, schemas, catalog, accepted input journal and
both build IDs for exact recovery; replacement code never silently opens old
durable state. Export only permitted projections and sanitized reports; preserve
failed attempts and wrapper exit statuses.

## Hosting limits and clocks

The HTTP/1 loopback supervisor uses pinned Rust deps; no HTTP executor runs
`Game`. A separate `systemd-user` transient service owns each match and verifies
its actual resource-group identity and kernel limits before loading catalog or
`Game`.

| Limit | Selected value |
| --- | --- |
| Registered matches | 2 |
| Per-worker kernel memory / swap / tasks | 4 GiB / zero / 32 |
| Queued calls per match | 16 |
| Accepted connections / admitted handlers | 64 / 64 |
| Concurrent polls | 1 per seat |
| Body read / handler / idle connection | 5 / 25 / 30 seconds |
| Worker Ready, recovery and RPC deadlines | 120 seconds |
| Worker stdio frame | At most 3 MiB |
| Automatic core advance quantum | 64 |
| External calls between automatic advances | At most 4 |
| Recovery attempts per actor lifetime | At most 3 |
| Initial per-seat idle clock | 30 minutes |

Queue admission, cancellation and connection/poll capacities bound independently;
matches have independent queues and processes. Clock checks run during continuous
polling (the 1 s interval starts after automatic worker work so slow ticks never
starve requests). Finished/faulted actors await notification rather than
spinning. Cleanup after cancellation, timeout, correlation failure or shutdown
kills/reaps the exact worker resource group; replacements start only once empty.

Clocks debit monotonic elapsed time only while idle with an offered ready
request (excluding validation, execution, querying and commit; readiness anchors
after durable commit). Recorded elapsed inputs replay exactly; unrecorded
downtime freezes. Expiry is a resource pause, not a Magic outcome.
