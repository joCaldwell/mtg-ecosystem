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

**Phase 1 answers.** Connecting is a device-style code (RFC 8628 alphabet, 10
minutes) carried in the `/servers/connect` fragment; the site stores only hashes of
the code and the `mvh_` key, which travels in the `Authorization` header only. The
relay is one WebSocket per server at `/api/servers/relay` (protocol and limits in
`packages/game/server/relay-protocol.ts`): bounded message size, pending requests,
rate, servers per owner and connections per site process, with heartbeats. A lost
connection or site restart stops the server's local games without ending them; the
site pauses each game, excludes the absence from lifetime and think time, and
resumes the same match as soon as the server reconnects (jittered 1–30 s backoff).
Removing a server closes its connection at once and interrupts its games without a
result. The engine runs automated seats under the user's systemd manager, so the
server needs a logged-in Linux session. From the repository:
`npm --prefix packages/game run server -- --site <origin>`; the end-to-end witness
is `packages/game/browser-checks/self-hosted-witness.ts`.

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

- Phase 1: how the download packages the Node seat consumers (a single
  executable versus a bundled runtime), and how updates are published and
  verified.
- Phase 2: how the lifecycle binding generalizes from one human seat to several
  without weakening seat isolation or exact recovery.
