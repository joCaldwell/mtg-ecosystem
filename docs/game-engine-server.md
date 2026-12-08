# Local Rust hosting contract

Kind: Contract.

## Hosted profiles

- Only `commander-foundations-v1` is hosted.
- Hands and libraries are private to their permitted viewers.
- Operational limits pause the game and never decide a rules outcome.

## Read-only product admission

`mtg-server admit-client` reads at most 65,536 bytes of strict duplicate-aware JSON on stdin and checks pod/catalog admission without mutating state.

## Product native lifecycle

- `mtg-server lifecycle ROOT` starts/supervises a hosted match from one bounded strict binding line.
- `mtg-server lifecycle-stop ROOT` advances the durable generation and stops the owner cleanly.
- `mtg-server lifecycle-join ROOT` joins the worker owner.
- `mtg-server lifecycle-profile PROFILE` reports exact executable pins and reviewed pod configuration.
- Only a lifecycle-issued operator pause authorizes recovery.

## Protocol authority and private streams

- [`protocol::ROUTES`](../packages/game-server/src/protocol.rs) defines protocol routes.
- The acting seat receives its `Decision` inside its `Observation`.
- Callers never choose a seat; authorization alone binds viewer identity.
- Transport counters and core quantities encode as exact decimal strings.
- Each authenticated seat has a private revisioned stream: ≤32 entries per page, ≤20 s long poll.
- Stale payment advice returns `409`.

## Durable ownership and retries

- Command idempotency keys on `(match, seat, command_id)`.
- Registry and worker directories are `0700`; private ledgers and credential files are `0600`.
- Seat capabilities are stored only as verifier hashes, never plaintext.

## Exact recovery and history costs

- Recovery is exact only: persisted matches resume solely under matching engine build, server build and catalog identity.
- Each viewer's `Knowledge` commits its complete ordered permitted-view history through a domain-separated rolling SHA-256 chain (`history_len`, `history_digest`) plus `last_view` rather than retaining every historical view in `State`. `state_digest` hashes canonical `State` bytes, so per-op digest cost and snapshot size are bounded in published-view count and grow only linearly with accepted-input count (`audit.journal`).
- Recovery and replay still prove every publication: durable records bind each after-state `state_sha256` (including every viewer's `history_digest`) and `publication_hashes`. `Query::Search` reconstructs complete `PermittedHistory` by replaying `Prepared` and `audit.journal` from boundary zero and verifying `(history_len, history_digest, last_view)`, so Search queries are O(game length) and one history work unit replays until the next distinct view appears.
