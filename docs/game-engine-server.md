# Local Rust hosting contract

Kind: Contract.

## Hosted profiles

`commander-foundations-v1` uses its reviewed pool. `dynamic` requires decks legal in the request’s format with every card executable. The profile pins the bulk manifest digest under install-root `catalog/` or `MULTIVERSE_CATALOG_DIR`. Validate the whole deck or board projection at registration. Match and worker pin that projection’s digest.

Limits pause play without deciding outcomes. At table capacity all seats receive `stop`. Only the owner may use `go_on` when offered to retry with more room. Keep the game active without think time while `status.json` reports `limit_stop`.

## Read-only product admission

`mtg-server admit-client` reads strict JSON from stdin, rejecting duplicate keys. [Request limits](../packages/game-server/src/start.rs) include the envelope.

- `admit` checks two to six decks. Return each admitted deck or reject its seat. Dynamic inspections list deck issues and all card gaps. Precon `fill` replaces unplayable cards and excess copies with basics in commander colours or Wastes if colourless. Count the main deck first, then drop excess or unplayable sideboard cards. Check and return the sideboard with its deck. No binding, match file or save includes one.
- Dynamic `check_board` returns all refusals. An empty checked list permits play. Request failures are separate. Never echo hidden cards.
- `mtg-server playable` lists every executable Oracle ID, legal in a format or not, with profile and catalog digest.

## Product native lifecycle

`mtg-server lifecycle ROOT` takes one bounded strict binding line (decks with a mode per seat, or a board, whose person is seat 0) and writes one owner-only `seat-N.json` per person. Ready gives the match catalog digest. `lifecycle-stop ROOT` advances generation and stops cleanly. `lifecycle-join ROOT` joins the owner. `lifecycle-profile PROFILE` reports executable pins and reviewed pod configuration. Only lifecycle’s own operator pause authorizes automatic recovery.

## Protocol authority and private streams

- [Seat routes](../packages/game-server/src/protocol.rs) derive the viewer solely from verified authorization. Never accept caller-selected seats. Restrict hands and libraries to permitted viewers. Only the acting seat receives its decision in its observation.
- A `resume`, `events` or `autopilot` answer that names a card carries its printed facts (`cards`, [printed.rs](../packages/game-server/src/printed.rs)). Nothing else sends a card. Never tell a seat another deck’s list, size per card, printings not yet seen or a digest covering it, the match catalog’s included. Yields a seat set itself disclose nothing.
- Only the operator may export a one-person board match via read-only `GET /v1/matches/{id}/board`. At a fault or limit the coordinator can read the last saved exportable board offline. Keep worker files `kept-board.json` and `halt-reason.txt` owner-only. Both can reveal hidden cards. Never log either or serve halt reasons.
- Encode transport counters and core quantities as exact decimal strings. Stale payment advice returns 409. Search names from pinned `names.json`, never match state.
- Private streams are revisioned per seat. Cap pages at 64 entries and polls at 20 seconds. Resume and expired cursors return latest publications by kind. Recovery retains stream entries only after the snapshot.
- Expect `view_replaced` initially and each turn. Accept it mid-turn too. Apply `view_changed` to that seat’s previous permitted view. Verify canonical JSON SHA-256 of the result or resume. Missing `events` means unknown, including replay, resume, expired cursors and oversized payloads. An empty list means none.

- The site's coordinator names the seat in every call for a person (`SeatCall`, [together.ts](../packages/game/shared/together.ts)), never the browser. The seat comes from `game_grants` alone, read again after every wait: whoever lost it gets 404, and their open poll ends. The host gets a `HostGame`: modes, decks and pins, no account, handle or title. An own deck is read by its owner's right at the revision they agreed to, a bot's by the lobby host's. Lands a person agreed to are in the deck before it leaves the site; the host fills only bots' decks and precons nobody was asked about. Which cards were refused goes to the deck's owner alone. It checks that a bearer belongs to the seat named, and passes on no worker output of a shared game.
- Every person has their own 30-minute clock. Whoever's runs out, leaves or is removed is replaced by a bot; only whoever ran out of time may come back. Away for two minutes, the others may have the table pass for them until they return. A game with nobody left playing their own seat ends without a result. The worker journals each change of a seat's player (`Action::Seat`), and commands sent before it are refused. Whoever concedes or loses is only out themselves: the host's status says so (`out`), they may keep watching, start another game, and end nothing any more. A clock stands still while the host is away.
- In a game with two or more people no idle stop is skipped, whatever the browser sends: skipping would tell that a seat can do nothing. Ability mutes do nothing there for the same reason; trigger rules count as in a game alone. Losing floating mana always asks. A game with one person follows the browser's settings.
- Someone is online while their browser asked for something, such as its next event poll, under 30 seconds ago. Held polls have their own room on the relay.
- A finished game's host answers reads until every person still seated has asked from the outcome's cursor, then 30 seconds for retries, 10 minutes at most ([final-reads.ts](../packages/game/server/final-reads.ts)). Whatever needs the host or the game's data stops it at once and never waits for that.

## Matches

- Only the site knows that a game belongs to a best of three. The host gets each game's decks and who goes first (`starting_player`); a retry that names another starter is refused, and without a name the host draws.
- [matches.ts](../packages/game/server/matches.ts) keeps every seat's deck and sideboard as first admitted and never fills or captures them again. The score is counted from completed games. A game without a result closes the match without a winner, as does starting anything else, or a deck the host now refuses.
- A drawn player chooses who begins game 1, then each game's loser; after a draw whoever chose last. Bots go first. The next game names the one it follows, and its deck and sideboard must hold exactly the registered cards.
- Nothing a browser is told names another seat's sideboard or that cards moved. In the history a match is one line; its games keep their own replays and are removed together.

## Automated seats

`mtg-server --worker DIR CATALOG ID MODES@PACE_MS [CONFIG]` takes one comma-separated mode per seat (`person`, `bot`, `passive`). Deck opponents are bots. Boards choose bot or passive. `MULTIVERSE_BOT_PACE_MS` defaults to zero, maximum 10,000.

[Policies](../packages/game-server/src/policy.rs) see only permitted observations and printed cards, never game state. Derive command ID and policy seed from the public decision token. Use the same decoder, revision and legality checks as humans. Replay durable answers without rerunning policies. Discard late answers. Try fallback and valid alternatives before pausing with `automation_failed`.

## Durable ownership and retries

Store only capability verifier hashes in the registry. Apply [private file modes](../packages/game-server/AGENTS.md). Deduplicate by match, seat and command ID.

Fully sync SQLite WAL before exposing command results, execution status or publications. Commit each broker step including automated answers atomically before replying. A precommit crash loses that step. Charge unchanged-phase ticks at next commit or planned stop. A crash refunds uncommitted time.

## Exact recovery and history costs

Require matching engine, server and catalog identities. Snapshot at step end after at least 64 records when every published view matches committed state. Verify the newest snapshot against its record’s `state_sha256`. Replay later records. Verify state digests at step ends and standalone records, `after_host` including viewer cursors on every record, and latest publications against replay.

Keep snapshot size and digest cost independent of publication count. Rebuild permitted search history from boundary zero with `Prepared` and `audit.journal`. Verify the viewer’s entire `Knowledge`.

Run `mtg-server case GAME_DIR OUT_DIR [--before N]` only for a closed one-person game Josh names or reports. Never search match folders. Use the original build and a new output directory outside the game and all git checkouts. Replay from the start produces `answers.txt` and, when available, the last exportable `board.json` before answer N. Both expose every seat’s hidden cards. Never commit or quote either file, decklists, seeds, match IDs or player identity.
