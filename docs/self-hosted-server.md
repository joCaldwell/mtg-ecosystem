# Self-hosted game server plan

Kind: Active plan. Delete when phase 4 lands, moving lasting rules into
[game-engine-server.md](game-engine-server.md), [game-client.md](game-client.md) and
package manuals.

**Goal (Josh, 2026-12-06).** Players download and run their own game server (like
a Minecraft server) and play on it from the hosted web app. Our own hosted servers
come later only if growth justifies them. This runs alongside engine admission and
card coverage, not instead of them.

## Decisions

- **One download, `multiverse-server`.** Carries the Rust host (with in-worker
  automated seats), bulk catalog, pinned Node and bundled relay client. Linux first.
- **Server dials out; site relays.** One outbound WebSocket to the site; players
  talk only to the site. Site runs no game logic and relays bounded messages
  (`packages/game/server/relay-protocol.ts`).
- **Existing account, no server account.** First run opens `/servers/connect`
  (reusing MCP approval; typed code fallback). Pairing code rides in the URL
  fragment and `mvh_` host key only in `Authorization`; site stores hashes of both.
  Each key is site-bound, host-only (never holds owner sign-in) and revocable per
  machine on Servers.
- **Server issues seats.** Product sign-in grants no Rust seat; site forwards joins
  and validates returned seat bootstraps. Deck lists played on a server reach that
  machine (disclosed on connect and join pages).
- **Owner-only starts.** Only the owner starts games and invites players; delegated
  starts come later.
- **Trust.** Host holds every hidden zone: fine among friends, not strangers or
  ranked play.
- **Versions.** Server reports exact identities on connect; mismatched builds show
  Update required.
- **Offline host.** Absence pauses games without a result (counts toward neither
  lifetime nor think time) and reconnect resumes the exact match; removing a server
  interrupts its games without a result.

Approved mockups (Josh): first run, connect, Servers, lobby and join pages
(`agent-state/self-hosted-server/`).

## Shape

**Lifecycle and limits.** Think time: 30 min/decision (site and host clocks; first
expiry interrupts). Supervision on a connected host tolerates 2 failed sweeps,
pauses as absence from the 3rd, and stops auto-resuming at 12. Pause
(`owner_paused`) counts like absence; only Resume restarts. End (`owner_ended`)
interrupts with no result at once (away host stops seats on reconnect; cause never
changes). Removing an ended game deletes its record and queues `owner_deleted` to
delete the host copy on the next approved build; a
[reported](deck-builder-contract.md#175-account-lifecycle) game's copy stays, and
data left after server or account removal is its owner's to delete. Restart drops
the connection so the host stops seats, reconnects at once and resumes games.
Needs a logged-in Linux session (systemd user manager). Run from checkout:
`npm --prefix packages/game run server -- --site <origin>`.

**Release and ship.** Releases ship with the approving site deploy so site and
server share `PROTOCOL_SCHEMA_SHA256`. `playable.json` (from `mtg-server playable`)
is a release asset pinned by URL, size and SHA-256 in
`packages/game/server/release.json` (never committed); site checks that pin once
for `/api/games/playable` and `/api/games/playable/decks` (no pin, no marks).

Pushing to `main` releases nothing; staging deploys `main` and may mismatch the
offered server. Release by fast-forwarding `ship`
(`git push origin origin/main:refs/heads/ship` or `<main sha>:refs/heads/ship`).
At 21:00 `ship-advance.timer` fast-forwards `ship` to `main` if `main` changed
outside the approval files. Every 2 min `ship-watch.timer` runs
`scripts/ship-watch.sh` in detached worktree `agent-state/coordinator/ship-runner`:
when `ship` differs from `release`'s build it ships that commit, then runs
`engine:bin-fill`; failed commits wait for `ship` to move. Logs:
`agent-state/coordinator/ship-<sha9>.log`, `ships.log`. Install after
`git worktree add --detach <ship-runner> origin/main`:

```sh
cp scripts/systemd/ship-* ~/.config/systemd/user/ && systemctl --user daemon-reload && systemctl --user enable --now ship-watch.timer ship-advance.timer
```

Stop: `systemctl --user disable --now ship-watch.timer ship-advance.timer`.
Manual equivalent (default `origin/main`; `--dry-run` stops before
publish/approve/snapshot/deploy):

```sh
sh scripts/engine-env.sh node scripts/server-release.mjs ship [--commit <main sha>] [--dry-run]
```

Under `agent-state/self-hosted-server/<commit12>/`, `ship` stops on first failure
(reruns reuse matching artifacts; shipped `ship.json` commit refused):

1. prepares witness worktree in parallel with building `multiverse-server-linux-x64.tar.gz`;
2. runs `packages/game/browser-checks/self-hosted-witness.ts` in parallel with the
   pre-promotion DB snapshot (deck-builder `OPERATIONS.md`) and draft GitHub
   release `server-<commit12>` with `playable.json` and `SHA256SUMS` (deleted on
   failure);
3. publishes the draft, commits only `qualification.ts` and `server/release.json`
   onto the shipped commit, merges into `origin/release` (exact tree) and
   `origin/main`, and pushes both atomically (never force-push);
4. polls Railway every 3 s until `SUCCESS`, falling back after 90 s or `SKIPPED`
   to `railway up --no-gitignore` on Docker-relevant files (`FAILED`/`CRASHED`/`REMOVED` fail);
5. verifies `/api/health` and `<meta name="multiverse-protocol">` (SSH fallback
   for older commits), writes `ship.json`, and cleans up worktree/archive.

**Self-update and rollback.** The download updates itself in the same terminal.
After hello and on retry the site offers a required release; the server accepts only
a newer one. The offer is held during live games, launches, seat stops and final reads (paused/absent games do not block;
recovery still requires exact identity). Stopped servers run
`multiverse-server update`. Site pins the repo release URL, size and SHA-256 and
GitHub serves bytes, so neither alone changes what runs. Server unpacks only the
hashed bytes (regular files/dirs under `multiverse-server/` only), checks every
file against `build.json`, keeps launcher and install dir fixed, and swaps
`current` to `builds/<commit>` by atomic rename under an install lock blocking
across `--data` dirs. Supervisor owns `server.pid` across restarts, rolls back if
the new build fails to connect within 60 s, preserves both builds with recovery
paths if rollback fails, and backs off a failed archive 5 min doubling to 30 min (new
archive tries at once). An interrupted restart saves the archive to verify against
the next offer.

## Phases

2. **Friends.** Invite links, 2–4 human seats with automated seats filling the
   rest, lobby and join page, per-seat think-time and leave handling.
3. **Windows and macOS.** Portable equivalents for systemd worker isolation and
   `flock` locks; signed builds.
4. **Our own servers.** Same download on our machines, listed in the picker.

## Open questions

- Phase 2: how lifecycle binding generalizes to multiple human seats without
  weakening seat isolation or exact recovery.
