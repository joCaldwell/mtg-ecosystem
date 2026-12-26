# Game client contracts

Kind: Contract.

## Scope

Browser client contract for authorized game sessions, command journaling, live table rules and native asset delivery over the host SDK.

## Package, privacy and presentation boundaries

- Observed characteristics win over static metadata; no heuristics or turn-time external fetches.
- Card images load only through the own-origin image route.
- The browser knows a card's printed facts only from the `cards` of its own reads. It keeps them for the session, beside the kept log over a reload, and in the replay.
- No service worker, no private cache, no URL secrets, no telemetry of private observations.
- Archived replays (`game_replays`) live only on the product server, each with the person whose browser recorded it, behind UI-only `no-store` routes with bounded sizes and own-origin art paths (never browser-cached); they are read-only recordings and never confer a seat or rules outcome. A table saves its recording when the game is over, with or without a result, and when its player is out or leaves. A later upload replaces it only if it holds more.

## Authorization, reads and ownership

- Bootstrap identity must match the host's pinned builds. The match's catalog digest is host-private: it names every deck.
- The table opens for the seat the site's `GameView` names, never one a file claims. What a tab keeps of a game is keyed by account, match and seat.
- A shared game names people by handle. Core and the log keep saying "Seat N"; names are put in where text is shown. Everyone has their own recap, rounds and replay of it, never a report or a practice game from it. Only the host resumes or ends it, also after leaving their seat; anyone still in it can leave for good. A seat passed for is taken back by its open page; one a bot took over, once its player opens the game or does anything.
- Between people everyone confirms their opening hand once, in the step where a card such as a Leyline is used. An empty question answered by the client would tell who holds none. One bar above the hand says who the table waits for, never a bot. Its clock is the site's `waited_ms`, or this page's once it saw the decision open.
- Seat capabilities live in memory only (discarded on unmount or reload).
- Acquire the exclusive Web Lock before every session network or journal operation.
- Cap `Retry-After` cooldowns at ≤60 s.

## Durable command journal

- IndexedDB `multiverse-command-journal`, store `commands`, keyed by `[origin, match, seat]`.
- Write each command beside its send, never ahead of it; a failed write does not block play.
- One move is one host round trip: the open long poll brings the new view, and an accepted decision is consumed once a read passes its expected revision without offering its token. Query execution status only for a recovered or unsettled accepted record.
- Cap unresolved records at ≤64 entries.

## Core action discovery

- Enforce only host-supplied counts and constraints; never infer legality from card text.
- Host `autopilot.rs` alone decides automatic passes, from stops, yields, Always pass rules and Full control, and empty declarations: while a creature could attack, only a yield chosen that same turn skips the question (Josh, 2026-12-26). Client sends settings, reads per-seat status and requests answers only for the token that status judged. Yields cover current stack items and targets; usable emptying mana passes only after warning; outside Full control, unpayable optional payments are refused. A standing answer covers one question of a card's own trigger, matched by its exact words, and is offered from the second trigger that asks it on; never a payment, target or mode, never under Full control. Added stops send at once; removed stops send after a pause or before the next command; both affect later steps only (Always pass rules, standing answers and ability mutes apply at once).
- On an auto-pay mismatch, hand payment selection back to the player.
- **Combat forecast (Josh, 2026-12-22):** Attacked chips show only core's damage forecast; client computes nothing and shows nothing or no hint when core has no result.
- **Board focus (Josh, 2026-12-14):** A picked board holds until the turn changes; unpicked, an eliminated player sees the turn player's board and a finished game shows the winner's. A click on a player card shows the board, also during a choice; only its button picks the player, except as an attack's target (Josh, 2026-12-26).
- **Decision bar and casting (Josh, 2026-12-24):** At priority the bar lists no card; while offering choices, Space never passes with an empty stack, never declines while a creature awaits a partner, never drops an attack and never casts without targets. Cancel sends wire `cancel` only; red marks only a refused answer (no draft errors). Payment strip uses core's counts only; label side effects and non-mana creature taps before commitment; confirm losing floating mana by default. Live looks count every shown card and wait even with none on offer; follow-up order answers only on exact candidate match. `Gallery`/`CenterStage` eligibility comes only from core (no opponent library); face-down exiled cards show their face only to a viewer core lets look.
- **Best of three (Josh, 2026-12-25):** Leaving the window that asks who begins never draws again. A match without a result stays reachable from Play, to continue or end. The score sits by the Panorama toggle.
- **Rules on/off from a board:** Starting rules from a playtest board launches a new game without altering the playtest. Switching rules off ends that game and reopens the playtest as it was or with the exported board (after a rules error, the last retained exportable board, if any) as one undo step after listing what the playtest cannot hold. While rules are on, nothing is placed or cast by hand; unrepresentable facts are refused all at once, never guessed; left-out cards and opponent decks stay remembered with that playtest only.

## Native delivery and operator procedure

`serve-client` requires numeric loopback, exact `Host`, absent or matching `Origin` and restrictive CSP (`nosniff`, `no-referrer`, frame denial).

Provision from repo root with actual filenames/digests, a fresh `0700` private registry parent and `0600` seat files. Append asset paths from [pool-symbols.json](../packages/game-server/tools/pool-symbols.json) to `export-client.ts`.

```sh
sh scripts/engine-env.sh node packages/game-server/tools/export-client.ts \
  /absolute/client/dist /absolute/new-public-bundle \
  index.html assets/EXACT.js assets/EXACT.css
/absolute/provision_client /absolute/NEW_REGISTRY /absolute/NEW_PRIVATE_EXPORT_DIR http://127.0.0.1:18741
/absolute/mtg-server serve-client /absolute/NEW_REGISTRY 127.0.0.1:18741 \
  /absolute/new-public-bundle BUNDLE_SHA256
```

## Qualification

[`sdk-qualification.json`](../packages/game/sdk-qualification.json) pins the qualified native build and catalog (schema hashes are derived); [packages/game/AGENTS.md](../packages/game/AGENTS.md#setup-and-checks) owns verification commands.
