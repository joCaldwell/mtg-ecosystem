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

Recovery is exact only: persisted matches resume solely under matching engine build, server build and catalog identity.
