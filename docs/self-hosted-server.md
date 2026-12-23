# Self-hosted game server plan

Kind: Active plan. Delete it when phase 4 lands, after moving lasting rules into
the [host contract](game-engine-server.md), [client contract](game-client.md) and
package manuals.

**Goal (Josh, 2026-12-06).** Players download and run their own game server, as
with a Minecraft server, manage it simply, and play on it from the hosted web app.
Our own hosted servers come later, only if the project grows enough to justify
them. Real-deck play still waits on engine admission and card coverage; this plan
builds the distribution path alongside that work, not instead of it.

## Decisions

- **One download, `multiverse-server`.** It carries the Rust host and the three
  automated seat consumers that today run inside the product process. Linux first.
- **The server dials out; the site relays.** Browsers on the HTTPS site cannot
  reach plain servers on other machines (mixed content, local network access
  prompts), and port forwarding or certificates ask too much of a host. The server
  keeps one outbound connection to the site; players only ever talk to the site.
  The site runs no game logic and relays bounded messages.
- **Existing account, no server account.** Running the server opens the browser
  to `/servers/connect`; a signed-in owner clicks Connect (Google sign-in first if
  needed; a typed code is the fallback for a machine without a browser). Reuse the
  existing account approval flow agents use for MCP. The server stores a key bound
  to the owner's account that can only host; it never holds the owner's sign-in,
  and the owner can disconnect one machine from the Servers page.
- **The server issues seats.** Product sign-in grants no Rust seat; the site
  forwards a join, the server admits the deck and returns that player's seat
  bootstrap, which the site validates as it does today. Deck lists played on a
  server reach that machine; connect and join pages say so.
- **Only the owner starts games** and invites people. Delegated starts come later.
- **Trust.** The host's machine holds every hidden zone, like a Minecraft host
  owns the world: fine among friends, not for strangers or ranked play.
- **Versions.** The server reports exact identities on connect; when the site
  needs another build, the Servers page shows Update required.
- **Offline host.** A game pauses and resumes exactly when its server reconnects;
  host absence is never a game result.

Mockups Josh approved: first run, connect page, Servers page, lobby and join page
(`agent-state/self-hosted-server/` under the local handoff directory).

## Shape

The game coordinator already drives the native host through `NativeGameAdapter`
(`packages/game/shared/contracts.ts`): admit, check a board, ensure, status, stop, the human-seat
proxy and bootstrap. Phase 1 adds a remote adapter on the site that performs those
operations over the server's connection, while the downloaded server performs them
locally with the existing lifecycle, whose worker plays the automated seats. The browser client, table
and native proxy route stay unchanged; the native human origin stays loopback on
the host machine. Server records and keys belong to the deck-builder backend
(migrations, account deletion); keys are a new additive token format.

**Phase 1 answers.** The pairing code rides in the `/servers/connect` fragment and
the `mvh_` key only in the `Authorization` header; the site stores hashes of both,
and each key is bound to the one site it paired with. Relay limits live in
`packages/game/server/relay-protocol.ts`. Losing the server pauses its games
without a result; absence counts toward neither lifetime nor think time, and a
reconnect resumes the same match. A connected host that fails supervision keeps
a live game through two failed sweeps; after that the game pauses as absence and
resumes on the next good sweep, until twelve failures in a row leave it for Resume. Think time is 30 minutes per decision, timed
by the site and by the server's native decision clock; whichever runs out first
interrupts the game as a decision timeout.
Removing a server interrupts its games without a result. Pausing a server's
games stops their seats with `owner_paused`, which counts like absence, and only
Resume restarts them. Ending a game interrupts it with `owner_ended` and no
result at once; an away server stops its seats when it reconnects. Removing an
ended game deletes its record and queues a stop job whose `owner_deleted` stop
also deletes the host's copy of the game, once that host next runs an approved
build; a [reported](deck-builder-contract.md#175-account-lifecycle) game's copy
stays. What a machine still holds once its server or account is gone is its
owner's to delete. An ended game only stops its seats; nothing changes its cause again.
Restart ends the connection; the server stops its seats,
reconnects at once and its games resume. The server needs a
logged-in Linux session (seats run under the systemd user manager). Run it with
`npm --prefix packages/game run server -- --site <origin>`.

**Download and updates.** The download is `multiverse-server-linux-x64.tar.gz`
(ustar, `gzip -n -1`), carrying release `mtg-server`, the bulk card catalog
(`catalog/`; `commander-dynamic` admits any deck whose cards reach Executes),
pinned Node (`inputs.lock.json`), esbuild-bundled server/seat workers and `build.json`
(commit, committer-time release number, exact identity, file SHA-256s and
payload digest over non-engine files). Releases come from merged main. `build`
uses a persistent clean worktree at `/var/tmp/multiverse-server-build/source`
with empty `RUSTFLAGS`, incremental release Cargo (`CARGO_INCREMENTAL=1`,
`CARGO_PROFILE_RELEASE_LTO=off`), an engine binary cache, a catalog cache
(`mtg-sim catalog build-ir` over the registered archive, per engine input),
hard-linked lockfile-keyed `node_modules` and cached SDK/Node runtimes.
`playable.json` (the Oracle IDs the release plays, from `mtg-server playable`)
is a release asset beside the archive; `server/release.json` names its URL,
size and SHA-256, and it is never committed. The site fetches it once, checked
against that pin, for the deck builder's "playable now" marks
(`GET /api/games/playable`, `GET /api/games/playable/decks`); with no pinned
list the deck builder shows no marks.

Every release ships with the site deploy that approves it, so the site's table
client and the offered server speak one protocol (`PROTOCOL_SCHEMA_SHA256`, the
hash of the tracked schema snapshot). Pushing to main releases nothing. To
release, move `ship` fast-forward (`git push origin origin/main:refs/heads/ship`
or `<main sha>:refs/heads/ship`; the first push creates it); at 21:00 `ship-advance.timer` fast-forwards it to main
when main changed outside the approval files. Every 2 minutes
`ship-watch.timer` runs `scripts/ship-watch.sh` in the detached worktree
`agent-state/coordinator/ship-runner`: when `ship` differs from release's
build it ships that commit, then `engine:bin-fill`; a failed commit waits for
`ship` to move. Logs: `agent-state/coordinator/ship-<sha9>.log`, one line per
run in `ships.log`. Install after `git worktree add --detach <ship-runner> origin/main`:
`cp scripts/systemd/ship-* ~/.config/systemd/user/ && systemctl --user daemon-reload && systemctl --user enable --now ship-watch.timer ship-advance.timer`;
stop with `systemctl --user disable --now ship-watch.timer ship-advance.timer`.
Staging deploys main, so it may offer a server whose protocol differs from its site.
Manual equivalent (default `origin/main`; `--dry-run` stops
before publish/approve/snapshot/deploy and prints per-step timings):

```sh
sh scripts/engine-env.sh node scripts/server-release.mjs ship [--commit <main sha>] [--dry-run]
```

Under `agent-state/self-hosted-server/<commit12>/` `ship` keeps its worktree,
build, witness receipt, logs, `snapshot.json` and `ship.json`, and stopping at
the first failure:

1. prepares the witness worktree (hard-linked cached deps/SDK) in parallel with
   building the archive and unpacked tree (`build`);
2. runs `browser-checks/self-hosted-witness.ts` (under a minute) in parallel
   with the pre-promotion DB snapshot (deck-builder `OPERATIONS.md`) and a draft
   GitHub release `server-<commit12>` with `playable.json` and `SHA256SUMS`
   (deleted on failure);
3. publishes the draft release, commits only `qualification.ts` and
   `server/release.json` onto the shipped commit, merges that approval into
   `origin/release` (exact tree) and `origin/main`, and pushes both
   atomically (never force-push);
4. polls Railway every 3 s until `SUCCESS`, falling back after 90 s or
   `SKIPPED` to `railway up --no-gitignore` on Docker-relevant files (`FAILED`,
   `CRASHED`, `REMOVED` fail);
5. verifies `/api/health` and `<meta name="multiverse-protocol">` (SSH fallback
   for older commits), writes `ship.json`, and cleans up the worktree/archive.

Reruns reuse matching builds, receipts, releases, approvals and merges; a
shipped commit (`ship.json`) is refused.

The download updates itself in the same terminal. After hello and on retry
the site offers only a required release, holding it during live games,
launches, seat stops and final reads. Paused and absent games do not block an
update. Recovery still requires the exact native identity. A stopped server
can install its last waiting offer with `multiverse-server update`.

The site pins the repository release URL, size and SHA-256. GitHub supplies
the bytes. The server accepts only a newer release and unpacks the bytes
it hashed, accepting only regular files and directories under
`multiverse-server/` and checking every file against `build.json`.
Keep the launcher and install directory fixed. Under the install lock,
select a complete `builds/<commit>` by atomic rename of `current`. Another
run from this install blocks the swap even with a different `--data`.
The supervisor owns `server.pid` across restarts. Keep the previous build
for rollback if the replacement fails to connect within a minute. On a
failed rollback preserve both builds and report their recovery paths.
Retry a failed archive after five minutes, doubling up to 30 minutes.
A new archive can be tried immediately. An interrupted restart saves the
download and checks it again against the next offer.

## Phases

1. **Your own server, solo, Linux.** Connection protocol and relay with bounded
   messages and per-server limits; the remote adapter; the downloadable server;
   connect page; Servers page (status, games, rename, pause, restart, remove,
   update notice); server picker on New game. Done when Josh plays the existing
   game against three automated seats on his own machine from production.
2. **Friends.** Invite links, two to four human seats with automated seats filling
   the rest, lobby and join page, per-seat think-time and leave handling.
3. **Windows and macOS.** Replace systemd worker isolation and `flock` locks with
   a portable equivalent of the same limits; signed builds.
4. **Our own servers.** The same download on our machines, listed in the picker.

## Open questions

- Phase 2: how the lifecycle binding generalizes from one human seat to several
  without weakening seat isolation or exact recovery.
