import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer, request } from "node:http";
import { promisify } from "node:util";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { approvePairing, createPairing } from "../../deck-builder/src/servers.ts";
import { newDeck, testDb, add } from "../../deck-builder/test/helpers.ts";
import { OWNER } from "../../deck-builder/test/actors.ts";
import { gameApplication } from "../server/index.ts";
import { createNativeLifecycle } from "../server/native-lifecycle.ts";
import { runBridge, type BridgeOptions } from "../server/self-hosted-bridge.ts";
import { parseHello, RELAY_LIMITS, validRemoteSeat, type ServerRelease } from "../server/relay-protocol.ts";
import { installRelease, payloadDigest, prepareInstall, readArchive, verifyInstall, verifyPackage } from "../server/self-hosted-update.ts";
import type { GameHistoryItem, GameIdentity, SeatCall, StoredGame, GameServersView, NativeGameAdapter, NativeGameStatus } from "../shared/contracts.ts";

const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "fixture-engine", server_build_id: "fixture-server" };
const HUMAN = "http://127.0.0.1:8791";
async function until(condition: () => boolean | Promise<boolean>, what: string) {
  for (const started = Date.now(); !await condition();) {
    if (Date.now() - started > 5_000) throw new Error(`Timed out waiting for ${what}`);
    await new Promise(resolve => setTimeout(resolve, 5));
  }
}

/** A site with only self-hosted play, and one paired server running a fake
 * local lifecycle behind the real relay and bridge. */
async function fixture(limits: Partial<Record<keyof typeof RELAY_LIMITS, number>> = {}, site: { qualified?: boolean; release?: ServerRelease | null } = {}) {
  const { createApp } = await import("../../deck-builder/src/app.ts");
  const db = testDb(), deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" }); add(db, deck, "id-solring");
  const pair = (name = "Den PC") => {
    const key = `mvh_${randomBytes(32).toString("base64url")}`;
    const { code } = createPairing(db, { key_sha256: createHash("sha256").update(key).digest("hex"), name: "box", platform: "Linux x64", version: "0.1.0" }, "127.0.0.1");
    return { key, server: approvePairing(db, OWNER, code, name) };
  };
  const { key, server } = pair();
  const calls: string[] = [], stops: string[] = [];
  let status: NativeGameStatus = { identity, consumers: ["running", "running", "running"], people: [{ seat: 0, waiting_since: null, clock_expired: false, out: false }], rule_fault: false, limit_stop: null, outcome: null, catalog_sha256: "c".repeat(64) };
  const local: NativeGameAdapter = {
    identity, lifecycle_qualified: true,
    async admit(_format, d) { calls.push("admit"); return { state: "supported", identity, decks: d }; },
    async checkBoard() { return { state: "checked", identity, refusals: [] }; },
    async board(game) { calls.push(`export:${game.id}`); return { before: "pause", started: { turn: 3 }, answer: { state: "ready", export: { board: { turn: 9 }, dropped: [] } } } as never; },
    async changeSeat({ seat, change }) { calls.push(`seat:${JSON.stringify([seat, change])}`); return { state: "changed", player: change.to, changes: change.changes + 1 }; },
    async lastAnswer(game) { calls.push(`answer:${game.id}`); return 41; },
    async ensure(game, _signal, board) { calls.push(`ensure:${game.id}`); if (board) calls.push(`board:${JSON.stringify([board, game.modes.slice(1)])}`); },
    async status() { return status; },
    async stop(_game, reason) { stops.push(reason); },
    async proxy({ request }) { return { status: 200, body: JSON.stringify({ echoed: request.path, auth: request.authorization }) }; },
    async humanBootstrap() { return "not-a-seat"; },
    validateHumanBootstrap: () => true,
  };
  const saved = process.env.DECKBUILDER_PUBLIC_ORIGIN;
  process.env.DECKBUILDER_PUBLIC_ORIGIN = "http://127.0.0.1:8787";
  const app = createApp(db, { mode: "hosted", resolveUiActor: () => OWNER, application: gameApplication({
    browser_session_qualified: false, supervision_interval_ms: 15, operation_timeout_ms: 2_000,
    self_hosted: { build_qualified: () => site.qualified ?? true, release: site.release ?? null, limits },
  }) });
  await new Promise<void>(resolve => app.server.listen(0, "127.0.0.1", resolve));
  const address = app.server.address(); assert.ok(address && typeof address !== "string");
  const base = `http://127.0.0.1:${address.port}`; process.env.DECKBUILDER_PUBLIC_ORIGIN = base;
  app.startApplication();
  const relay = new URL("/api/servers/relay", base); relay.protocol = "ws:";
  const bridges = new Set<AbortController>();
  const logs: string[] = [], updates: [boolean, ServerRelease | null, boolean][] = [];
  function connect(bridgeKey = key, adapter = local, extra: Partial<BridgeOptions> = {}) {
    const stop = new AbortController(); bridges.add(stop);
    const done = runBridge({ relay, key: bridgeKey, adapter, human_origin: HUMAN, server_version: "0.1.0", platform: "Linux x64", log: line => logs.push(line), payload_sha256: null, update: (required, release, waiting) => updates.push([required, release, waiting]),
      revoked: async () => (await fetch(base + "/api/servers/pairing", { headers: { Authorization: `Bearer ${bridgeKey}` } })).status === 401, ...extra }, stop.signal);
    return { stop: () => { stop.abort(); return done; }, done };
  }
  const api = (path: string, init: RequestInit = {}) => fetch(base + path, { ...init, headers: { "Content-Type": "application/json", Origin: base, ...init.headers } });
  const revision = () => (db.prepare("SELECT revision FROM decks WHERE id=?").get(deck) as { revision: number }).revision;
  const seats = () => Array.from({ length: 4 }, () => ({ deck_id: deck, expected_revision: revision() }));
  const record = (id: string) => JSON.parse((db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(id) as { record_json: string }).record_json) as StoredGame;
  return {
    db, deck, key, server, base, api, revision, seats, record, calls, stops, logs, updates, connect, pair, local,
    /** Resolves once the server said hello and the site holds its adapter. */
    online: async (id: string) => { await until(async () => ((await api("/api/games/servers").then(r => r.json()) as GameServersView).servers.find(s => s.id === id)?.status === "online"), "hello"); },
    setStatus: (s: Partial<NativeGameStatus>) => { status = { ...status, ...s }; },
    async close() {
      for (const bridge of bridges) bridge.abort();
      await app.close(); db.close();
      if (saved === undefined) delete process.env.DECKBUILDER_PUBLIC_ORIGIN; else process.env.DECKBUILDER_PUBLIC_ORIGIN = saved;
    },
  };
}

test("a board is checked and started on the owner's server over the relay", async () => {
  const f = await fixture();
  try {
    const post = (path: string, body: object) => f.api(path, { method: "POST", body: JSON.stringify({ board: { turn: 3 }, server_id: f.server.id, ...body }) }).then(r => r.json());
    assert.equal((await post("/api/games/board/check", {})).admission.reason, "server_offline");
    f.connect(); await f.online(f.server.id);
    const refusals = [{ at: { seat: 1 }, code: "unknown_card" }], check = f.local.checkBoard;
    f.local.checkBoard = async () => ({ state: "checked", identity, refusals: refusals as never });
    assert.deepEqual((await post("/api/games/board/check", {})).admission, { state: "refused", refusals });
    f.local.checkBoard = check;
    const launch = (last: string) => post("/api/games", { opponents: ["bot", "passive", last], board_seats: [0, 1, 2, 3], deck_id: f.deck, request_id: "self_hosted_board_01" });
    assert.match((await launch("person")).error, /opponent/);
    const { game } = await launch("bot");
    assert.deepEqual([game.state, game.from_board], ["active", true]);
    assert.ok(f.calls.includes('board:[{"turn":3},["bot","passive","bot"]]'));
    // The game as a board comes back the same way, or the reason it can't yet.
    const read = (path: string) => f.api(`/api/games/${game.id}/${path}`, {}).then(r => r.json());
    assert.deepEqual((await read("board")).board, { state: "ready", before: "pause", started: { turn: 3 }, export: { board: { turn: 9 }, dropped: [] }, seats: [0, 1, 2, 3] });
    f.local.board = async () => ({ started: {}, answer: { state: "not_now", reason: "deciding" } }) as never;
    assert.deepEqual([(await read("board")).board, await read("board/ready")], [{ state: "not_now", reason: "deciding" }, { not_now: "deciding" }]);
    f.setStatus({ rule_fault: true }); await until(() => f.record(game.id).state === "paused", "rules error");
    f.local.board = async (_game, fault) => ({ before: "error", started: {}, answer: { state: "ready", export: fault } }) as never;
    assert.partialDeepStrictEqual((await read("board")).board, { before: "error", export: true }, "a game a rules error stopped still answers");
    await f.api(`/api/games/${game.id}/end`, { method: "POST", body: "{}" });
    assert.deepEqual(await read("board/ready"), { not_now: "game_over" });
  } finally { await f.close(); }
});
test("an owner's game runs on their server over the relay, pauses while it is away and resumes the same match", async () => {
  const f = await fixture();
  try {
    const launch = () => f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "self_hosted_launch_01", server_id: f.server.id }) });
    // Away servers admit nothing; a foreign or malformed server is 404.
    assert.equal((await launch().then(r => r.json())).admission.reason, "server_offline");
    assert.equal((await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "self_hosted_launch_02", server_id: "f".repeat(32) }) })).status, 404);
    const bridge = f.connect();
    await until(async () => (await launch().then(r => r.json())).game?.state === "active", "launch");
    const game = (await f.api("/api/games").then(r => r.json())).games[0] as StoredGame;
    assert.equal(game.server, f.server.id); assert.ok(f.calls.includes(`ensure:${game.id}`));
    // The native proxy route is unchanged; the request crosses the relay intact.
    const proxied = await f.api(`/api/games/${game.id}/native/v1/matches/${game.id}/events?after=1`, { headers: { Authorization: `Bearer ${"e".repeat(64)}` } }).then(r => r.json());
    assert.deepEqual(proxied, { echoed: `/v1/matches/${game.id}/events?after=1`, auth: `Bearer ${"e".repeat(64)}` });
    // A seat that does not bind this game and the server's loopback origin is refused.
    assert.equal((await f.api(`/api/games/${game.id}/seat`, { method: "POST", body: "{}" })).status, 503);

    // Losing the server stops its local games without ending them and pauses
    // the game from the moment it was last supervised.
    await bridge.stop();
    assert.ok(f.stops.includes("shutdown"));
    await until(() => f.record(game.id).state === "paused", "absence pause");
    const paused = f.record(game.id);
    assert.equal(paused.pause, "native_unavailable"); assert.equal(paused.outcome, null); assert.ok(paused.absent_since != null);
    assert.equal((await f.api(`/api/games/${game.id}/resume`, { method: "POST", body: "{}" }).then(r => r.json())).admission.reason, "server_offline");
    await new Promise(resolve => setTimeout(resolve, 30));

    // Reconnecting resumes the same match by itself.
    const ensures = f.calls.filter(c => c === `ensure:${game.id}`).length;
    const again = f.connect();
    await until(() => f.record(game.id).state === "active", "resume after reconnect");
    const resumed = f.record(game.id);
    assert.equal(resumed.absent_since, null); assert.ok((resumed.absent_ms ?? 0) >= 30); assert.ok(resumed.resumed_at! >= paused.absent_since!);
    assert.ok(f.calls.filter(c => c === `ensure:${game.id}`).length > ensures);
    assert.equal(resumed.id, game.id);

    // Removing the server interrupts the game and revokes the key on reconnect.
    assert.equal((await f.api(`/api/servers/${f.server.id}`, { method: "DELETE" })).status, 200);
    await until(() => f.record(game.id).state === "interrupted", "removal interrupts");
    assert.equal(f.record(game.id).outcome, null); assert.equal(f.record(game.id).consumers_stopped, true);
    await again.stop();
    assert.equal(await f.connect().done, "revoked");
  } finally { await f.close(); }
});

test("replies to the site's own requests never spend the relay's frame budget", async () => {
  const f = await fixture({ frames_per_second: 5 });
  try {
    const bridge = f.connect();
    await until(async () => (await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "self_hosted_rate_01", server_id: f.server.id }) }).then(r => r.json())).game?.state === "active", "launch");
    const game = (await f.api("/api/games").then(r => r.json())).games[0] as StoredGame;
    // Thirty reads in flight answer far faster than five frames a second,
    // and so do the late answers to thirty reads the browser gave up on.
    const echo = f.local.proxy!;
    f.local.proxy = async (call, signal) => { if (call.request.path.includes("/events")) await new Promise(r => setTimeout(r, 60)); return echo(call, signal); };
    const read = (path = "resume", signal?: AbortSignal) => f.api(`/api/games/${game.id}/native/v1/matches/${game.id}/${path}`, { headers: { Authorization: `Bearer ${"e".repeat(64)}` }, signal }).then(r => r.status, () => 0);
    await Promise.all(Array.from({ length: 30 }, () => read("events?after=1", AbortSignal.timeout(20))));
    await new Promise(r => setTimeout(r, 120));
    for (let round = 0; round < 2; round++) assert.deepEqual(await Promise.all(Array.from({ length: 30 }, () => read())), Array(30).fill(200));
    assert.ok(!f.logs.some(line => line.startsWith("Lost the connection"))); assert.ok(!f.stops.includes("shutdown"));
    await bridge.stop();
  } finally { await f.close(); }
});

test("the relay checks upgrades and hello, then disconnects a banned owner", async () => {
  const f = await fixture({ heartbeat_ms: 20 });
  try {
    const upgrade = (headers: Record<string, string>, path = "/api/servers/relay") => new Promise<number>(resolve => {
      const req = request(f.base + path, { headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": randomBytes(16).toString("base64"), ...headers } });
      req.on("response", res => { res.resume(); resolve(res.statusCode!); });
      req.on("upgrade", (res, socket) => { socket.destroy(); resolve(res.statusCode!); });
      req.on("error", () => resolve(0));
      req.end();
    });
    assert.equal(await upgrade({}), 401);
    assert.equal(await upgrade({ Authorization: `Bearer mvh_${randomBytes(32).toString("base64url")}` }), 401);
    assert.equal(await upgrade({ Authorization: `Bearer ${f.key}`, Origin: f.base }), 403);
    assert.equal(await upgrade({}, `/api/servers/relay?key=${f.key}`), 404);
    const bridge = f.connect();
    await f.online(f.server.id);
    f.db.prepare("UPDATE users SET standing = 'banned' WHERE id = ?").run(OWNER.user_id);
    let revoked = false;
    void bridge.done.then(result => { revoked = result === "revoked"; });
    await until(() => revoked, "ban closes the open relay");
    const hello = { type: "hello", version: 1, server_version: "0.1.0", platform: "Linux x64", identity, human_origin: HUMAN, lifecycle_qualified: true, payload_sha256: "e".repeat(64) };
    assert.ok(parseHello(hello)); assert.ok(parseHello({ ...hello, payload_sha256: null }));
    for (const bad of [{ human_origin: "http://example.com:1" }, { human_origin: "http://localhost:8791" }, { version: 2 }, { identity: { ...identity, catalog_sha256: "x" } }, { lifecycle_qualified: "yes" }, { payload_sha256: "E".repeat(64) }, { payload_sha256: undefined }])
      assert.equal(parseHello({ ...hello, ...bad }), null);
    const game = { id: "a".repeat(32), identity, seat: 0 };
    assert.equal(validRemoteSeat("{}", game, HUMAN), false);
  } finally { await f.close(); }
});

test("think time runs on the site's clock, whatever the server's clock says", async () => {
  const f = await fixture();
  try {
    f.connect();
    await f.online(f.server.id);
    const launched = await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "self_hosted_clock_01", server_id: f.server.id }) }).then(r => r.json());
    const id = launched.game.id as string;
    await until(() => f.record(id).state === "active", "active");
    // A server clock an hour ahead is neither invalid status nor a long wait.
    const waiting = (waiting_since: number | null) => f.setStatus({ people: [{ seat: 0, waiting_since, clock_expired: false, out: false }] });
    const ahead = Date.now() + 3_600_000, before = Date.now();
    waiting(ahead);
    await until(() => f.record(id).waits[0]?.host_since === ahead, "first wait");
    let game = f.record(id);
    assert.equal(game.state, "active");
    assert.ok(game.waits[0]!.since >= before && game.waits[0]!.since <= Date.now());
    // The same wait keeps its site time on later sweeps.
    const seen = game.waits[0]!.since;
    await new Promise(r => setTimeout(r, 50));
    assert.equal(f.record(id).waits[0]?.since, seen);
    // A clock far behind does not time the human out early.
    waiting(5);
    await until(() => f.record(id).waits[0]?.host_since === 5, "second wait");
    await new Promise(r => setTimeout(r, 50));
    game = f.record(id);
    assert.equal(game.state, "active"); assert.ok(game.waits[0]!.since > seen);
    waiting(null);
    await until(() => f.record(id).waits.length === 0, "no wait");
  } finally { await f.close(); }
});

test("the Servers view shows status and games; pause, restart and remove act on one server", async () => {
  const release = { build: "a".repeat(40), release: 100, bytes: 123, sha256: "d".repeat(64),
    url: "https://github.com/joCaldwell/mtg-ecosystem/releases/download/server-aaaaaaaaaaaa/multiverse-server-linux-x64.tar.gz" };
  const site = { qualified: true, release };
  const f = await fixture({ heartbeat_ms: 20 }, site);
  try {
    const view = async () => await f.api("/api/games/servers").then(r => r.json()) as GameServersView;
    const other = f.pair("Laptop");
    const den = async () => (await view()).servers.find(s => s.id === f.server.id)!;
    let servers = (await view()).servers;
    assert.deepEqual(servers.map(s => [s.name, s.status, s.games.length]).sort(), [["Den PC", "offline", 0], ["Laptop", "offline", 0]]);
    // Restart and pause need the owner; an away server cannot restart.
    assert.equal((await f.api(`/api/games/servers/${"f".repeat(32)}/pause`, { method: "POST", body: "{}" })).status, 404);
    assert.deepEqual(await f.api(`/api/games/servers/${f.server.id}/restart`, { method: "POST", body: "{}" }).then(r => r.json()), { restarted: false });
    f.connect();
    await f.online(f.server.id);
    const launched = await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "self_hosted_view_01", server_id: f.server.id }) }).then(r => r.json());
    const id = launched.game.id as string;
    await until(() => f.record(id).state === "active", "active");
    servers = (await view()).servers;
    const [online, away] = [servers.find(s => s.id === f.server.id)!, servers.find(s => s.id === other.server.id)!];
    assert.equal(online.status, "online"); assert.equal(online.engine_build_id, identity.engine_build_id);
    assert.deepEqual(online.games.map(g => g.id), [id]); assert.equal(away.status, "offline");

    // Pausing stops the seats; supervision leaves it paused and Resume restarts the same match.
    assert.deepEqual(await f.api(`/api/games/servers/${f.server.id}/pause`, { method: "POST", body: "{}" }).then(r => r.json()), { paused: 1 });
    let game = f.record(id);
    assert.equal(game.state, "paused"); assert.equal(game.pause, "owner_paused"); assert.equal(game.consumers_stopped, true); assert.ok(f.stops.includes("owner_paused"));
    await new Promise(r => setTimeout(r, 60));
    assert.equal(f.record(id).state, "paused");
    assert.equal((await f.api(`/api/games/${id}/resume`, { method: "POST", body: "{}" }).then(r => r.json())).game.state, "active");
    game = f.record(id);
    assert.equal(game.absent_since, null); assert.ok((game.absent_ms ?? 0) >= 60);

    // Restart ends the connection; the server stops its seats, reconnects at
    // once and the game resumes by itself.
    const shutdowns = f.stops.filter(r => r === "shutdown").length;
    assert.deepEqual(await f.api(`/api/games/servers/${f.server.id}/restart`, { method: "POST", body: "{}" }).then(r => r.json()), { restarted: true });
    await until(() => f.logs.includes("Restarting…"), "restart");
    assert.ok(f.stops.filter(r => r === "shutdown").length > shutdowns);
    await until(async () => (await den()).status === "online" && f.record(id).state === "active", "back after restart");

    // The relay withholds the download during play, then offers it without
    // a reconnect once the seats stop. A paused game can stay on disk.
    site.qualified = false;
    await until(() => f.updates.at(-1)?.[2] === true, "update on hold");
    assert.deepEqual(f.updates.at(-1), [true, null, true]);
    await f.api(`/api/games/servers/${f.server.id}/pause`, { method: "POST", body: "{}" });
    await until(() => !!f.updates.at(-1)?.[1], "update offered");
    assert.deepEqual(f.updates.at(-1), [true, release, false]);
    assert.equal((await f.api(`/api/servers/${f.server.id}`, { method: "DELETE" })).status, 200);
    await until(() => f.record(id).state === "interrupted", "removal ends the paused game");
    assert.equal(f.record(id).outcome, null);
    assert.deepEqual((await view()).servers.map(s => s.id), [other.server.id]);
  } finally { await f.close(); }
});
test("the owner ends a game with no result and removes it, an away server catching up when it reconnects", async () => {
  const f = await fixture();
  try {
    const launch = async (request: string) => {
      const id = (await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: request, server_id: f.server.id }) }).then(r => r.json())).game.id as string;
      await until(() => f.record(id).state === "active", "active"); return id;
    };
    const end = (id: string) => f.api(`/api/games/${id}/end`, { method: "POST", body: "{}" });
    const remove = (id: string) => f.api(`/api/games/${id}`, { method: "DELETE" });
    const count = (reason: string) => f.stops.filter(r => r === reason).length;
    const jobs = () => (f.db.prepare("SELECT COUNT(*) AS n FROM game_stop_jobs").get() as { n: number }).n;
    let bridge = f.connect();
    await f.online(f.server.id);
    // Online: the seats stop now; a live game cannot be removed, an ended one cannot end again.
    const first = await launch("self_hosted_end_01");
    // A report opened but never sent does not keep the game.
    assert.deepEqual(await f.api(`/api/games/${first}/report`, { method: "POST", body: JSON.stringify({ request_id: "report_request_0001" }) }).then(r => r.json()), { sent: false });
    assert.ok(f.calls.includes(`answer:${first}`));
    assert.equal((await remove(first)).status, 409);
    assert.equal((await end(first)).status, 200);
    let game = f.record(first);
    assert.deepEqual([game.state, game.pause, game.outcome, game.consumers_stopped], ["interrupted", "owner_ended", null, true]);
    assert.equal(count("owner_ended"), 1); assert.equal((await end(first)).status, 409);
    await new Promise(r => setTimeout(r, 50));
    assert.equal(f.record(first).state, "interrupted");
    assert.deepEqual((await f.api("/api/games/servers").then(r => r.json()) as GameServersView).servers[0]!.games.map(g => g.id), [first]);
    assert.equal((await remove(first)).status, 200);
    await until(() => count("owner_deleted") === 1 && jobs() === 0, "server deletes the game");
    assert.deepEqual((await f.api("/api/games").then(r => r.json())).games, []);

    // Away: the site ends it at once; the server stops it on reconnect, and a
    // removal made while it is away reaches it on the next connect.
    const second = await launch("self_hosted_end_02");
    await bridge.stop();
    await until(() => f.record(second).state === "paused", "absence");
    assert.equal((await end(second)).status, 200);
    assert.deepEqual([f.record(second).state, f.record(second).consumers_stopped], ["interrupted", false]);
    // It reconnects on a new build: the seats stop and the game stays ended by the owner.
    bridge = f.connect(f.key, { ...f.local, identity: { ...identity, engine_build_id: "fixture-engine-2" } });
    await until(() => f.record(second).consumers_stopped, "stop on reconnect");
    assert.deepEqual([f.record(second).state, f.record(second).pause], ["interrupted", "owner_ended"]);
    await bridge.stop();
    assert.equal((await remove(second)).status, 200);
    await new Promise(r => setTimeout(r, 50));
    assert.equal(jobs(), 1);
    bridge = f.connect();
    await until(() => count("owner_deleted") === 2 && jobs() === 0, "deletion on reconnect");

    // A replacement server with the same identity but no saved match cannot deal again.
    const third = await launch("self_hosted_end_03");
    await bridge.stop();
    const directory = mkdtempSync(join(tmpdir(), "empty-host-"));
    try {
      const empty = createNativeLifecycle({ identity, directory, executable: "/missing", humanOrigin: HUMAN });
      f.connect(f.key, { ...f.local, ensure: empty.ensure });
      await until(() => f.record(third).state === "interrupted", "missing match");
      assert.deepEqual([f.record(third).pause, f.record(third).outcome], ["native_unavailable", null]);
      const { games } = await f.api("/api/games/history").then(r => r.json()) as { games: GameHistoryItem[] };
      assert.deepEqual(games.filter(item => item.id === third).map(item => item.result), [null]);
    } finally { rmSync(directory, { recursive: true, force: true }); }
  } finally { await f.close(); }
});
const sha = (bytes: string | Buffer) => createHash("sha256").update(bytes).digest("hex");
/** A download like scripts/server-release.mjs builds: ustar, with build.json
 * listing every file. `tamper` edits the tree after build.json is written. */
async function pack(dir: string, name: string, build: string, release: number, marker: string, tamper?: (root: string) => void, tarArgs: string[] = []) {
  const root = join(dir, name, "multiverse-server");
  mkdirSync(join(root, "bin"), { recursive: true });
  mkdirSync(join(root, "app"));
  writeFileSync(join(root, "marker"), marker);
  writeFileSync(join(root, "multiverse-server"), "launcher", { mode: 0o755 });
  writeFileSync(join(root, "bin/mtg-server"), `engine ${marker}`, { mode: 0o755 });
  writeFileSync(join(root, "bin/node"), `#!/bin/sh\nexec "${process.execPath}" "$@"\n`, { mode: 0o755 });
  writeFileSync(join(root, "app/self-hosted-main.mjs"), marker === "old"
    ? 'process.on("disconnect", () => process.exit()); process.send({type:"offer", release:JSON.parse(process.argv[2])});'
    : 'console.log(process.cwd()); process.send({type:"offer", release:null});');
  const files = ["bin/mtg-server", "marker", "multiverse-server", "bin/node", "app/self-hosted-main.mjs"].map(path => ({ path, sha256: sha(readFileSync(join(root, path))) }));
  writeFileSync(join(root, "build.json"), JSON.stringify({ build, release, identity, payload_sha256: payloadDigest(files), node: "26.11.1", files }));
  tamper?.(root);
  await promisify(execFile)("tar", ["--format=ustar", ...tarArgs, "-czf", join(dir, `${name}.tgz`), "-C", join(dir, name), "multiverse-server"]);
  return readFileSync(join(dir, `${name}.tgz`));
}

test("the supervisor verifies the offered archive and restarts in place with the previous build intact", async () => {
  const dir = mkdtempSync(join(tmpdir(), "mv-update-"));
  const build = "d".repeat(40);
  const packed = await Promise.all([
    pack(dir, "good", build, 2_000, "new").then(b => ["good", b] as const),
    pack(dir, "link", build, 2_000, "new", root => symlinkSync("/etc/passwd", join(root, "extra"))).then(b => ["link", b] as const),
    pack(dir, "extra", build, 2_000, "new", root => writeFileSync(join(root, "extra"), "x")).then(b => ["extra", b] as const),
    pack(dir, "edited", build, 2_000, "new", root => writeFileSync(join(root, "marker"), "evil")).then(b => ["edited", b] as const),
    pack(dir, "dotdot", build, 2_000, "new", undefined, ["-P", "--transform", "s,^multiverse-server/marker,multiverse-server/../marker,"]).then(b => ["dotdot", b] as const),
    pack(dir, "gnu", build, 2_000, "new", undefined, ["--format=gnu"]).then(b => ["gnu", b] as const),
    pack(dir, "installed", "c".repeat(40), 1_000, "old").then(b => ["installed", b] as const),
  ]);
  const archives = new Map<string, Buffer>(packed.filter(([k]) => k !== "installed"));
  const http = createServer((req, res) => res.end(archives.get(req.url!.slice(1, -7))));
  await new Promise<void>(resolve => http.listen(0, "127.0.0.1", resolve));
  const address = http.address(); assert.ok(address && typeof address !== "string");
  const offer = (name: string) => ({ build, release: 2_000, url: `http://127.0.0.1:${address.port}/${name}.tar.gz`, sha256: sha(archives.get(name)!), bytes: archives.get(name)!.length });
  const root = join(dir, "multiverse-server");
  execFileSync("tar", ["-xzf", join(dir, "installed.tgz"), "-C", dir]);
  const current = verifyInstall(root), inode = statSync(root).ino, launcher = statSync(join(root, "multiverse-server")).ino;
  prepareInstall(root, root, current);
  const active = join(root, "current");
  try {
    const good = offer("good");
    for (const [wrong, why] of [[{ sha256: "0".repeat(64) }, /does not match/], [{ bytes: good.bytes - 1 }, /larger/], [{ build: "e".repeat(40) }, /different build/],
      [{ release: 1_000 }, /not newer/], [offer("link"), /link or special/], [offer("extra"), /does not list/], [offer("edited"), /marker does not match/],
      [offer("dotdot"), /unexpected path/], [offer("gnu"), /corrupt tar header|link or special/]] as const) {
      await assert.rejects(installRelease(root, current, { ...good, ...wrong }, AbortSignal.timeout(5_000)), why);
      assert.equal(readFileSync(join(active, "marker"), "utf8"), "old");
    }
    // Use a separate foreground supervisor with its cwd inside the install.
    const run = join(dir, "run.mjs");
    writeFileSync(run, `
      import { supervise } from "${new URL("../server/self-hosted-supervisor.ts", import.meta.url)}";
      import { verifyInstall } from "${new URL("../server/self-hosted-update.ts", import.meta.url)}";
      import { realpathSync } from "node:fs";
      process.exitCode = await supervise(process.cwd(), realpathSync("current"), verifyInstall("current"), "update.json");
    `);
    const { stdout } = await promisify(execFile)(process.execPath, [run, JSON.stringify(good)], { cwd: root, timeout: 10_000 });
    assert.ok(stdout.split("\n").includes(root));
    assert.equal(statSync(root).ino, inode);
    assert.equal(statSync(join(root, "multiverse-server")).ino, launcher);
    assert.equal(verifyInstall(active).release, 2_000);
    assert.equal(verifyInstall(join(root, "builds", current.build)).release, 1_000);
    // publish reads the same build.json from the archive's bytes.
    assert.equal(verifyPackage(readArchive(archives.get("good")!)).build, build);
  } finally { http.close(); rmSync(dir, { recursive: true, force: true }); }
});

test("site caches admission by exact deck content and server identity, expires on hello, and bundles opening", async () => {
  const f = await fixture();
  try {
    const validSeat = (game: SeatCall) => JSON.stringify({
      bootstrap_version: 1, protocol_version: 2, server_origin: HUMAN, match_id: game.id, viewer: 0,
      capability: "a".repeat(64), engine_build_id: identity.engine_build_id, server_build_id: identity.server_build_id,
    });
    const adapter: NativeGameAdapter = {
      ...f.local,
      async humanBootstrap(game) { return validSeat(game); },
      async proxy({ request: req }) {
        if (req.path === "/client-config.json") return { status: 200, body: JSON.stringify({ client_config_version: 1, server_origin: HUMAN }) };
        if (req.path.endsWith("/resume")) return { status: 200, body: '{"stub":"resume"}' };
        return { status: 404, body: "{}" };
      },
    };
    let bridge = f.connect(f.key, adapter);
    await f.online(f.server.id);
    // Automatic background admission populates cache; launch reuses it (no second relay: admit) and bundles opening.
    assert.equal((await f.api("/api/games/admission", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), server_id: f.server.id }) }).then(r => r.json())).admission.state, "supported");
    assert.equal(f.calls.filter(c => c === "admit").length, 1);
    const launched = await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "cache_open_launch_01", server_id: f.server.id }) }).then(r => r.json());
    assert.equal(f.calls.filter(c => c === "admit").length, 1);
    assert.equal(launched.opening?.resume, '{"stub":"resume"}');
    const seat = await f.api(`/api/games/${launched.game.id}/seat`, { method: "POST", body: "{}" }).then(r => r.json());
    assert.equal(seat.opening?.resume, '{"stub":"resume"}');
    // End game, reconnect (new hello invalidates cache), and verify launch calls admit again.
    assert.equal((await f.api(`/api/games/${launched.game.id}/end`, { method: "POST", body: "{}" })).status, 200);
    await bridge.stop();
    bridge = f.connect(f.key, adapter);
    await f.online(f.server.id);
    await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "cache_open_launch_02", server_id: f.server.id }) });
    assert.equal(f.calls.filter(c => c === "admit").length, 2);
  } finally { await f.close(); }
});

test("speculative relay ensure claims in one round trip, evicts on host TTL, and pauses cleanly if claim fails", async () => {
  const f = await fixture();
  try {
    const validSeat = (game: SeatCall) => JSON.stringify({
      bootstrap_version: 1, protocol_version: 2, server_origin: HUMAN, match_id: game.id, viewer: 0,
      capability: "a".repeat(64), engine_build_id: identity.engine_build_id, server_build_id: identity.server_build_id,
    });
    const adapter: NativeGameAdapter = {
      ...f.local,
      async humanBootstrap(game) { return validSeat(game); },
      async proxy({ request: req }) {
        if (req.path === "/client-config.json") return { status: 200, body: JSON.stringify({ client_config_version: 1, server_origin: HUMAN }) };
        if (req.path.endsWith("/resume")) return { status: 200, body: '{"stub":"spec-resume"}' };
        return { status: 404, body: "{}" };
      },
    };
    const bridge = f.connect(f.key, adapter, { speculative_ttl_ms: 80 });
    await f.online(f.server.id);
    assert.equal((await f.api("/api/games/admission", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), server_id: f.server.id }) }).then(r => r.json())).admission.state, "supported");
    await until(() => f.calls.some(c => c.startsWith("ensure:")), "speculative ensure");
    assert.deepEqual((await f.api("/api/games").then(r => r.json())).games, []);
    const specEnsureCount = f.calls.filter(c => c.startsWith("ensure:")).length;
    const claimed = await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "spec_claim_launch_01", server_id: f.server.id }) }).then(r => r.json());
    assert.equal(claimed.game.state, "active");
    assert.equal(claimed.opening?.resume, '{"stub":"spec-resume"}');
    assert.equal(f.calls.filter(c => c.startsWith("ensure:")).length, specEnsureCount);
    assert.equal((await f.api(`/api/games/${claimed.game.id}/end`, { method: "POST", body: "{}" })).status, 200);
    // Simulate a rare race where the host TTL evicts before claim arrives: claim returns false and game interrupts cleanly without re-dealing.
    const stopsBefore = f.stops.filter(s => s === "owner_deleted").length;
    assert.equal((await f.api("/api/games/admission", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), server_id: f.server.id }) }).then(r => r.json())).admission.state, "supported");
    await until(() => f.stops.filter(s => s === "owner_deleted").length > stopsBefore, "host speculative ttl");
    const missed = await f.api("/api/games", { method: "POST", body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats(), request_id: "spec_claim_launch_02", server_id: f.server.id }) }).then(r => r.json());
    await until(() => f.record(missed.game.id).state === "interrupted" && f.record(missed.game.id).consumers_stopped, "interrupted and stopped after failed claim");
    assert.equal(f.record(missed.game.id).pause, "native_unavailable");
    assert.equal(f.record(missed.game.id).outcome, null);
    assert.ok(f.stops.includes("native_unavailable"));
    await bridge.stop();
  } finally { await f.close(); }
});
