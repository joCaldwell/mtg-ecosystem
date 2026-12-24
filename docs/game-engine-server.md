# Local Rust hosting contract

Kind: Contract.

## Hosted profiles

- `commander-foundations-v1` hosts its reviewed 25-card pool.
- `commander-dynamic` admits any Commander deck whose every card executes in the bulk catalog at `catalog/` under the install root (or `MULTIVERSE_CATALOG_DIR`). Its profile identity `catalog_sha256` is that catalog's `manifest.json` digest.
- A `commander-dynamic` match's catalog is the attached bulk projection of its four admissible decks, or of its board's cards, checked whole at registry creation; the match, worker and seat catalog digests are that projection's.
- Hands and libraries are private to their permitted viewers.
- Operational limits pause the game and never decide a rules outcome. At a limit on the table's size every seat's lifecycle carries `stop`; where a larger room exists, the game's owner may send `go_on`, and the game plays on from before the move that met the limit. `status.json` says `limit_stop`; the product keeps such a game `active`, with no think time.

## Read-only product admission

`mtg-server admit-client` reads at most 65,536 bytes of strict duplicate-aware JSON on stdin and checks pod/catalog admission of all four seat decks without mutating state. It answers per seat: `admitted` with the deck the game plays, or `rejected`; a `commander-dynamic` rejection carries `inspection` (Rust `DeckInspection`): deck issues and every failing card with its gap codes. A seat sent with `fill` (a bot's precon, `commander-dynamic` only) has each main-deck card that cannot execute replaced by a basic land of its commander's colour identity (Wastes if colourless).

The same command answers `operation: "check_board"` for a hand-built board (Rust `BoardStart`, at most 768 KiB with its request, and 16 makers and 16 keywords a token; `commander-dynamic` only): `checked` with every `BoardRefusal`, none meaning it can start. Any other failure is `rejected`, never a refusal.

`mtg-server playable` prints `{profile, catalog_sha256, oracle_ids}`: the Oracle IDs a `commander-dynamic` deck may hold.

## Product native lifecycle

- `mtg-server lifecycle ROOT` starts/supervises a hosted match from one bounded strict binding line holding its start: four seat decks or a board (seat 0 the human's). Its ready line names the match catalog digest the seats are bound to.
- `mtg-server lifecycle-stop ROOT` advances the durable generation and stops the owner cleanly.
- `mtg-server lifecycle-join ROOT` joins the worker owner.
- `mtg-server lifecycle-profile PROFILE` reports exact executable pins and, for a reviewed profile, its pod configuration.
- Only a lifecycle-issued operator pause authorizes recovery.

## Protocol authority and private streams

- [`protocol::ROUTES`](../packages/game-server/src/protocol.rs) defines protocol routes.
- The acting seat receives its `Decision` inside its `Observation`.
- `GET /v1/matches/{id}/board` answers the operator capability alone, never a seat: it exports a one-person board match whole (Rust `BoardExport`) or says why not now, and changes nothing. A rule fault or a limit leaves such a match's last main-phase board in its worker directory as owner-only `kept-board.json`; the coordinator reads that, whether or not the host runs. When any match's worker halts on an error or panic, it appends the reason to owner-only `halt-reason.txt` in that directory; it can show hidden cards and is never logged or served.
- Callers never choose a seat; authorization alone binds viewer identity.
- Transport counters and core quantities encode as exact decimal strings.
- Each authenticated seat has a private revisioned stream: ≤64 entries per page, ≤20 s long poll.
- The worker pages each seat's newest entries, up to 8 MiB (`recent::RING_BYTES`, about four whole games' streams for a human seat), from memory; an older cursor gets the latest publication of each kind and skips forward. Recovery's ring holds only records replayed after the last snapshot.
- A live view entry always carries `events` (`[]` included); a resume, an older cursor, an entry replayed by recovery or a view too large for them carries none, and readers treat that step as a gap: its events are unknown.
- A seat's view arrives whole (`view_replaced`) only as its first view, the first of each turn, or for a resume or older cursor. Otherwise `view_changed` carries the changes from that seat's previous permitted view plus the SHA-256 of the new full view's canonical JSON. A client that misses the digest reads `resume`; there are no periodic full sends.
- Each view is serialised once in the worker; the parent forwards page bytes raw. The site and relay gzip bodies of 1 KiB or more.
- Stale payment advice returns `409`.
- The card-name search reads only the shipped `names.json`, never the match: a reply must not tell what a deck holds.

## Automated seats

- `mtg-server --worker DIR CATALOG ID AUTOMATION [CONFIG]`: `AUTOMATION` is `MODES@PACE_MS`, one mode per seat (`person`, `bot`, `passive`), e.g. `person,bot,bot,passive@0`. The lifecycle makes a deck match's seats 1-3 bots and takes a board's from its binding's `opponents` (`bot` or `passive`); `MULTIVERSE_BOT_PACE_MS` (default 0, at most 10,000) spaces their answers.
- The worker answers an automated seat's decision right after publishing it, inside the same broker step, up to 64 answers or 100 ms per step, so readers see a long bot turn between steps; no HTTP or process hop.
- Seat boundary: a policy gets only that seat's permitted `Observation` (with its `Decision`) and returns an `Answer`. The worker submits it as that seat's `Decision` command (same decoder, revision check and core validation as a human), with `command_id` and policy seed derived from the public decision token. Answers are ordinary durable records, so recovery replays them and policies need not be deterministic.
- Seam: [`policy::SeatPolicy`](../packages/game-server/src/policy.rs) `decide(PolicyInput{seat, observation, seed, deadline}) -> Answer`. A `bot` seat is [`Practice`](../packages/game-server/src/practice.rs): the simulator's `Policy::Develop` over that same `Observation` and the match's printed cards, never the `Game`, so it lacks core's price quotes. `Scripted` answers what it can't and, after a Cancel or an attack or block declaration that comes back unpaid, plays the rest of that turn. `Scripted` is plain heuristics over the seat's view (land, then the costliest affordable spell, then abilities on its own main phase; attacks, survivable or forced blocks; opponents first for targets), each priority action tried once a turn so a rewound cast never loops. A model plugs in through `Seats::with_policy(seat, policy, budget)`: in-process directly, or a blocking or out-of-process client through `Threaded`, which drops answers after the deadline. A late, invalid or failed answer falls back to `fallback` (pass priority, keep, commander to command zone, otherwise the minimum pick); if that fails too, the game pauses with `automation_failed`. Any resource pause or fault reports `consumers` as failed.

## Durable ownership and retries

- Command idempotency keys on `(match, seat, command_id)`.
- Registry and worker directories are `0700`; private ledgers and credential files are `0600`.
- Seat capabilities are stored only as verifier hashes.
- Durable state: bootstrap, operation records, command and execution rows, viewer heads, and each seat's latest publication per kind.
- SQLite runs WAL; a commit carrying a command result, execution status or publication syncs fully, so power loss never takes back what a client saw. Exception: one broker step (an advance, clock control or autopilot change plus the automated answers it triggers) is one SQLite transaction, synced once before the worker replies; a crash before its commit drops the whole step.
- A tick that changes no phase writes nothing; the next commit or a planned stop records the elapsed time, and a crash before that refunds it.

## Exact recovery and history costs

- Persisted matches resume only under matching engine build, server build and catalog identity.
- Each viewer's `Knowledge` retains `(history_len, last_view)` rather than every historical view; per-op `state_digest` cost and snapshot size grow only with accepted inputs (`audit.journal`), not published views.
- Recovery starts from the newest state snapshot, stored at a step end at least 64 records after the last one where every seat's published view matches the committed view and accepted only if it equals that record's `state_sha256`, and replays only the later records. Each broker step's last record and every record outside a step bind the after-state `state_sha256`, every record binds `after_host` (including `viewer_cursors`), and stored latest publications must equal replay. `Query::Search` reconstructs complete `PermittedHistory` by replaying `Prepared` and `audit.journal` from boundary zero and verifying the seat's whole `Knowledge`; Search is O(game length).
- `mtg-server case GAME_DIR OUT_DIR [--before N]`, run with the build that wrote the closed match, replays it from the start and writes `board.json` (the last exportable board before answer N) and `answers.txt`. Both show every seat's hidden cards: the command takes only a match one person played and an `OUT_DIR` outside any git checkout. Never commit or quote either file, a decklist, a seed, a match ID or whose game it was. Agents run it only on a game Josh names or reports, and never search the match folders.
