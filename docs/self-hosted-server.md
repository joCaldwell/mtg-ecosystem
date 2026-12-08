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
(`packages/game/shared/contracts.ts`): admit, ensure, status, stop, the human-seat
proxy and bootstrap. Phase 1 adds a remote adapter on the site that performs those
operations over the server's connection, while the downloaded server performs them
locally with the existing lifecycle and bot supervision. The browser client, table
and native proxy route stay unchanged; the native human origin stays loopback on
the host machine. Server records and keys belong to the deck-builder backend
(migrations, account deletion); keys are a new additive token format.

**Phase 1 answers.** The pairing code rides in the `/servers/connect` fragment and
the `mvh_` key only in the `Authorization` header; the site stores hashes of both,
and each key is bound to the one site it paired with. Relay limits live in
`packages/game/server/relay-protocol.ts`. Losing the server pauses its games
without a result; absence counts toward neither lifetime nor think time, and a
reconnect resumes the same match. Think time is 30 minutes per decision, timed
by the site and by the server's native decision clock; whichever runs out first
interrupts the game as a decision timeout.
Removing a server interrupts its games without a result. Pausing a server's
games stops their seats with `owner_paused`, which counts like absence, and only
Resume restarts them. Ending a game interrupts it with `owner_ended` and no
result at once; an away server stops its seats when it reconnects. Removing an
ended game deletes its record and queues a stop job whose `owner_deleted` stop
also deletes the host's copy of the game, once that host next runs an approved
build. An ended game only stops its seats; nothing changes its cause again.
Restart ends the connection; the server stops its seats,
reconnects at once and its games resume. The server needs a
logged-in Linux session (seats run under the systemd user manager). Run it with
`npm --prefix packages/game run server -- --site <origin>`; the end-to-end witness
is `packages/game/browser-checks/self-hosted-witness.ts`.

**Download and updates.** The download is `multiverse-server-linux-x64.tar.gz`
(ustar), a bundled runtime: the release `mtg-server` (catalog embedded), the
pinned official Node (`inputs.lock.json`), the server and seat consumers bundled
by esbuild, and `build.json`. That names the commit, its release number (the
commit's committer time), the exact identity, every file's SHA-256 and the payload
digest over every file but `mtg-server`. Releases come from merged main. The
build exports the commit into the fixed root `/var/tmp/multiverse-server-build`
with empty `RUSTFLAGS`, so two builds of one commit give the same bytes.

Self-hosted builds qualify through this audited packaged run, and every
release ships with the site deploy that approves it, so the site's table client
and the offered server speak one protocol (`protocolSchemaHash`). One
command does it for a main commit (default `origin/main`):

```sh
sh scripts/engine-env.sh node scripts/server-release.mjs ship [--commit <main sha>]
```

Under `agent-state/self-hosted-server/<commit12>/` it keeps a detached worktree
pinned to the commit (never the shared checkout), the build, the witness
receipt, logs, the snapshot key and `ship.json`. In order, stopping at the first
failure, it:

1. installs the locked Node dependencies, builds the SDK and the archive
   (`build`), unpacks it and runs `browser-checks/self-hosted-witness.ts` on it
   (about 10 minutes);
2. replaces `approvedServerBuilds` in `qualification.ts` with this build's exact
   identity, payload and protocol, citing the archive and receipt digests;
3. publishes: `publish` refuses a build `qualification.ts` does not approve or a
   release number not above the tracked one, creates the GitHub release
   `server-<commit12>` with `SHA256SUMS` and writes `server/release.json`;
4. commits only those two files, pushes `server-release/<commit12>` and opens
   its PR;
5. takes the pre-promotion snapshot (deck-builder `OPERATIONS.md`) and pushes to
   `release` a merge of the approval whose tree is exactly the approval's
   (release holds approval branches, main their squashes, so it never merges
   text);
6. follows that commit's Railway deployment to `SUCCESS`. When Railway skips
   it or starts none, it says so and uploads the commit's tracked files with
   `railway up --no-gitignore` (without that flag the upload drops the tracked
   SDK identity); `FAILED`, `CRASHED` or `REMOVED` fail. It then requires
   `/api/health`, the protocol hash in the running bundle, the approval and the
   offer in the container, and no non-request error in the deployment's logs;
7. squash-merges the PR, deletes its branch and the worktree.

A rerun resumes: a build or witness receipt for the same archive is kept, and
an existing release, branch, PR, release merge or upload is reused when it
holds the same bytes. A shipped commit (`ship.json`) is refused.

After every hello the site says whether it needs another build and offers that
release. The server keeps the offer only while it is required and newer than
itself, and `multiverse-server update` installs it. The site names the URL (this
repository's releases only), size and SHA-256, and GitHub supplies the bytes, so
neither alone changes what runs. `update` unpacks the bytes it hashed, accepting
only regular files and directories under `multiverse-server/`. It checks every
digest against `build.json` and swaps by rename. One install-level lock keeps an
update apart from every server run from that install, whatever its `--data`.

## Phases

1. **Your own server, solo, Linux.** Connection protocol and relay with bounded
   messages and per-server limits; the remote adapter; the downloadable server;
   connect page; Servers page (status, games, rename, pause, restart, remove,
   update notice); server picker on New game. Done when Josh plays the existing
   game against three automated seats on his own machine from production.
2. **Friends.** Invite links, two to four human seats with automated seats filling
   the rest, lobby and join page, per-seat think-time and leave handling.
3. **Windows and macOS.** Replace systemd worker isolation and `flock` leases with
   a portable equivalent of the same limits; signed builds.
4. **Our own servers.** The same download on our machines, listed in the picker.

## Open questions

- Phase 2: how the lifecycle binding generalizes from one human seat to several
  without weakening seat isolation or exact recovery.
