import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { approvePairing, createPairing } from "../../deck-builder/src/servers.ts";
import { newDeck, testDb, add } from "../../deck-builder/test/helpers.ts";
import { OWNER } from "../../deck-builder/test/actors.ts";
import { currentServerRelease, gameApplication } from "../server/index.ts";
import { runBridge } from "../server/self-hosted-bridge.ts";
import { parseHello, parseRelease, RELAY_LIMITS, validRemoteSeat, type ServerRelease } from "../server/relay-protocol.ts";
import { installableOffer, installRelease, lockInstall, markRunning, payloadDigest, readArchive, verifyInstall, verifyPackage, type PackagedBuild } from "../server/self-hosted-update.ts";
import type { GameIdentity, GameRecord, GameServersView, NativeGameAdapter, NativeGameStatus } from "../shared/contracts.ts";

const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "fixture-engine", server_build_id: "fixture-server" };
const HUMAN = "http://127.0.0.1:8791";
async function until(condition: () => boolean | Promise<boolean>, what: string) {
  for (const started = Date.now(); !await condition();) {
    if (Date.now() - started > 5_000) throw new Error(`Timed out waiting for ${what}`);
    await new Promise(resolve => setTimeout(resolve, 20));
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
  let status: NativeGameStatus = { identity, consumers: ["running", "running", "running"], human_waiting_since: null, outcome: null };
  const local: NativeGameAdapter = {
    identity, lifecycle_qualified: true,
    async admit(d) { calls.push("admit"); return { state: "supported", identity, deck_sha256: d.sha256, launch_ready: true }; },
    async ensure(game) { calls.push(`ensure:${game.id}`); },
    async status() { return status; },
    async stop(_game, reason) { stops.push(reason); },
    async proxy(_game, request) { return { status: 200, body: JSON.stringify({ echoed: request.path, auth: request.authorization }) }; },
    async humanBootstrap() { return "not-a-seat"; },
    validateHumanBootstrap: () => true,
  };
  const saved = process.env.DECKBUILDER_PUBLIC_ORIGIN;
  process.env.DECKBUILDER_PUBLIC_ORIGIN = "http://127.0.0.1:8787";
  const app = createApp(db, { mode: "hosted", resolveUiActor: () => OWNER, application: gameApplication({
    browser_session_qualified: false, supervision_interval_ms: 40, operation_timeout_ms: 2_000,
    self_hosted: { build_qualified: () => site.qualified ?? true, release: site.release ?? null, limits },
  }) });
  await new Promise<void>(resolve => app.server.listen(0, "127.0.0.1", resolve));
  const address = app.server.address(); assert.ok(address && typeof address !== "string");
  const base = `http://127.0.0.1:${address.port}`; process.env.DECKBUILDER_PUBLIC_ORIGIN = base;
  app.startApplication();
  const relay = new URL("/api/servers/relay", base); relay.protocol = "ws:";
  const bridges = new Set<AbortController>();
  const logs: string[] = [], updates: [boolean, ServerRelease | null][] = [];
  function connect(bridgeKey = key, adapter = local) {
    const stop = new AbortController(); bridges.add(stop);
    const done = runBridge({ relay, key: bridgeKey, adapter, human_origin: HUMAN, server_version: "0.1.0", platform: "Linux x64", log: line => logs.push(line), payload_sha256: null, update: (required, release) => updates.push([required, release]),
      revoked: async () => (await fetch(base + "/api/servers/pairing", { headers: { Authorization: `Bearer ${bridgeKey}` } })).status === 401 }, stop.signal);
    return { stop: () => { stop.abort(); return done; }, done };
  }
  const api = (path: string, init: RequestInit = {}) => fetch(base + path, { ...init, headers: { "Content-Type": "application/json", Origin: base, ...init.headers } });
  const revision = () => (db.prepare("SELECT revision FROM decks WHERE id=?").get(deck) as { revision: number }).revision;
  const record = (id: string) => JSON.parse((db.prepare("SELECT record_json FROM game_launches WHERE id=?").get(id) as { record_json: string }).record_json) as GameRecord;
  return {
    db, deck, key, server, base, api, revision, record, calls, stops, logs, updates, connect, pair, local,
    /** Resolves once the server said hello and the site holds its adapter. */
    online: async (id: string) => { await until(() => (db.prepare("SELECT last_seen_at FROM game_servers WHERE id=?").get(id) as { last_seen_at: string | null }).last_seen_at !== null, "hello"); await new Promise(r => setTimeout(r, 50)); },
    setStatus: (s: Partial<NativeGameStatus>) => { status = { ...status, ...s }; },
    async close() {
      for (const bridge of bridges) bridge.abort();
      await app.close(); db.close();
      if (saved === undefined) delete process.env.DECKBUILDER_PUBLIC_ORIGIN; else process.env.DECKBUILDER_PUBLIC_ORIGIN = saved;
    },
  };
}

test("an owner's game runs on their server over the relay, pauses while it is away and resumes the same match", async () => {
  const f = await fixture();
  try {
    const launch = () => f.api("/api/games", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), request_id: "self_hosted_launch_01", server_id: f.server.id }) });
    // Away servers admit nothing; a foreign or malformed server is 404.
    assert.equal((await launch().then(r => r.json())).admission.reason, "native_unavailable");
    assert.equal((await f.api("/api/games", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), request_id: "self_hosted_launch_02", server_id: "f".repeat(32) }) })).status, 404);
    const bridge = f.connect();
    await until(async () => (await launch().then(r => r.json())).game?.state === "active", "launch");
    const game = (await f.api("/api/games").then(r => r.json())).games[0] as GameRecord;
    assert.equal(game.server, f.server.id); assert.ok(f.calls.includes(`ensure:${game.id}`));
    // The native proxy route is unchanged; the request crosses the relay intact.
    const proxied = await f.api(`/api/games/${game.id}/native/v1/observation?x=1`, { headers: { Authorization: `Bearer ${"e".repeat(64)}` } }).then(r => r.json());
    assert.deepEqual(proxied, { echoed: "/v1/observation?x=1", auth: `Bearer ${"e".repeat(64)}` });
    // A seat that does not bind this game and the server's loopback origin is refused.
    assert.equal((await f.api(`/api/games/${game.id}/seat`, { method: "POST", body: "{}" })).status, 503);

    // Losing the server stops its local games without ending them and pauses
    // the game from the moment it was last supervised.
    await bridge.stop();
    assert.ok(f.stops.includes("shutdown"));
    await until(() => f.record(game.id).state === "paused", "absence pause");
    const paused = f.record(game.id);
    assert.equal(paused.pause, "native_unavailable"); assert.equal(paused.outcome, null); assert.ok(paused.absent_since != null);
    assert.equal((await f.api(`/api/games/${game.id}/resume`, { method: "POST", body: "{}" }).then(r => r.json())).admission.reason, "native_unavailable");
    await new Promise(resolve => setTimeout(resolve, 60));

    // Reconnecting resumes the same match by itself.
    const ensures = f.calls.filter(c => c === `ensure:${game.id}`).length;
    const again = f.connect();
    await until(() => f.record(game.id).state === "active", "resume after reconnect");
    const resumed = f.record(game.id);
    assert.equal(resumed.absent_since, null); assert.ok((resumed.absent_ms ?? 0) >= 60); assert.ok(resumed.resumed_at! >= paused.absent_since!);
    assert.ok(f.calls.filter(c => c === `ensure:${game.id}`).length > ensures);
    assert.equal(resumed.id, game.id);

    // Removing the server revokes its key: the open connection is closed by
    // the next heartbeat, and a reconnect learns it was removed for good.
    assert.equal((await f.api(`/api/servers/${f.server.id}`, { method: "DELETE" })).status, 200);
    await until(() => f.record(game.id).state === "interrupted", "removal interrupts");
    assert.equal(f.record(game.id).outcome, null); assert.equal(f.record(game.id).consumers_stopped, true);
    await again.stop();
    assert.equal(await f.connect().done, "revoked");
  } finally { await f.close(); }
});

test("the relay refuses keys in URLs, browser origins and unknown keys; hello is strict", async () => {
  const f = await fixture();
  try {
    const upgrade = (headers: Record<string, string>, path = "/api/servers/relay") => new Promise<number>(resolve => {
      import("node:http").then(({ request }) => {
        const req = request(f.base + path, { headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": randomBytes(16).toString("base64"), ...headers } });
        req.on("response", res => { res.resume(); resolve(res.statusCode!); });
        req.on("upgrade", (res, socket) => { socket.destroy(); resolve(res.statusCode!); });
        req.on("error", () => resolve(0));
        req.end();
      });
    });
    assert.equal(await upgrade({}), 401);
    assert.equal(await upgrade({ Authorization: `Bearer mvh_${randomBytes(32).toString("base64url")}` }), 401);
    assert.equal(await upgrade({ Authorization: `Bearer ${f.key}`, Origin: f.base }), 403);
    assert.equal(await upgrade({}, `/api/servers/relay?key=${f.key}`), 404);
    assert.equal(await upgrade({ Authorization: `Bearer ${f.key}` }), 101);
    const hello = { type: "hello", version: 1, server_version: "0.1.0", platform: "Linux x64", identity, human_origin: HUMAN, lifecycle_qualified: true, payload_sha256: "e".repeat(64) };
    assert.ok(parseHello(hello)); assert.ok(parseHello({ ...hello, payload_sha256: null }));
    for (const bad of [{ human_origin: "http://example.com:1" }, { human_origin: "http://localhost:8791" }, { version: 2 }, { identity: { ...identity, catalog_sha256: "x" } }, { lifecycle_qualified: "yes" }, { payload_sha256: "E".repeat(64) }, { payload_sha256: undefined }])
      assert.equal(parseHello({ ...hello, ...bad }), null);
    const game = { id: "a".repeat(32), identity } as GameRecord;
    assert.equal(validRemoteSeat("{}", game, HUMAN), false);
  } finally { await f.close(); }
});

/** Holds a relay connection open without saying hello; resolves its status. */
function dial(base: string, key: string, sockets: { destroy(): void }[]) {
  return new Promise<number>(resolve => {
    import("node:http").then(({ request }) => {
      const req = request(base + "/api/servers/relay", { headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": randomBytes(16).toString("base64"), Authorization: `Bearer ${key}` } });
      req.on("response", res => { res.resume(); resolve(res.statusCode!); });
      req.on("upgrade", (res, socket) => { sockets.push(socket); resolve(res.statusCode!); });
      req.on("error", () => resolve(0));
      req.end();
    });
  });
}

test("connections still owing hello count against their server key and their owner", async () => {
  const f = await fixture({ connections_per_owner: 3 });
  const sockets: { destroy(): void }[] = [];
  try {
    const other = f.pair("Office");
    assert.equal(await dial(f.base, f.key, sockets), 101);
    assert.equal(await dial(f.base, f.key, sockets), 101);
    assert.equal(await dial(f.base, f.key, sockets), 429);
    assert.equal(await dial(f.base, other.key, sockets), 101);
    assert.equal(await dial(f.base, other.key, sockets), 429);
  } finally { for (const socket of sockets) socket.destroy(); await f.close(); }
});

test("a server that never answers admission exhausts only its own slots", async () => {
  const f = await fixture();
  try {
    const slow = f.pair("Slow box");
    const hanging: NativeGameAdapter = { ...f.local, admit: (_deck, signal) => new Promise((_, reject) => signal.addEventListener("abort", () => reject(new Error("aborted")))) };
    f.connect(); f.connect(slow.key, hanging);
    await f.online(f.server.id); await f.online(slow.server.id);
    const admit = (server: string) => f.api("/api/games/admission", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), server_id: server }) }).then(r => r.json()) as Promise<{ admission: { state: string; reason?: string } }>;
    const stuck = Array.from({ length: 4 }, () => admit(slow.server.id));
    await new Promise(r => setTimeout(r, 100));
    const started = Date.now();
    assert.equal((await admit(slow.server.id)).admission.reason, "native_unavailable");
    assert.equal((await admit(f.server.id)).admission.state, "supported");
    assert.ok(Date.now() - started < 1_000);
    for (const answer of await Promise.all(stuck)) assert.equal(answer.admission.reason, "native_unavailable");
  } finally { await f.close(); }
});

test("think time runs on the site's clock, whatever the server's clock says", async () => {
  const f = await fixture();
  try {
    f.connect();
    await f.online(f.server.id);
    const launched = await f.api("/api/games", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), request_id: "self_hosted_clock_01", server_id: f.server.id }) }).then(r => r.json());
    const id = launched.game.id as string;
    await until(() => f.record(id).state === "active", "active");
    // A server clock an hour ahead is neither invalid status nor a long wait.
    const ahead = Date.now() + 3_600_000, before = Date.now();
    f.setStatus({ human_waiting_since: ahead });
    await until(() => f.record(id).host_waiting_since === ahead, "first wait");
    let game = f.record(id);
    assert.equal(game.state, "active");
    assert.ok(game.human_waiting_since! >= before && game.human_waiting_since! <= Date.now());
    // The same wait keeps its site time on later sweeps.
    const seen = game.human_waiting_since;
    await new Promise(r => setTimeout(r, 120));
    assert.equal(f.record(id).human_waiting_since, seen);
    // A clock far behind does not time the human out early.
    f.setStatus({ human_waiting_since: 5 });
    await until(() => f.record(id).host_waiting_since === 5, "second wait");
    await new Promise(r => setTimeout(r, 120));
    game = f.record(id);
    assert.equal(game.state, "active"); assert.ok(game.human_waiting_since! > seen!);
    f.setStatus({ human_waiting_since: null });
    await until(() => f.record(id).human_waiting_since === null, "no wait");
    assert.equal(f.record(id).host_waiting_since, null);
  } finally { await f.close(); }
});

test("the Servers view shows status and games; pause, restart and remove act on one server", async () => {
  const f = await fixture();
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
    const launched = await f.api("/api/games", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), request_id: "self_hosted_view_01", server_id: f.server.id }) }).then(r => r.json());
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
    await new Promise(r => setTimeout(r, 150));
    assert.equal(f.record(id).state, "paused");
    assert.equal((await f.api(`/api/games/${id}/resume`, { method: "POST", body: "{}" }).then(r => r.json())).game.state, "active");
    game = f.record(id);
    assert.equal(game.absent_since, null); assert.ok((game.absent_ms ?? 0) >= 150);

    // Restart ends the connection; the server stops its seats, reconnects at
    // once and the game resumes by itself.
    const shutdowns = f.stops.filter(r => r === "shutdown").length;
    assert.deepEqual(await f.api(`/api/games/servers/${f.server.id}/restart`, { method: "POST", body: "{}" }).then(r => r.json()), { restarted: true });
    await until(() => f.logs.includes("Restarting…"), "restart");
    assert.ok(f.stops.filter(r => r === "shutdown").length > shutdowns);
    await until(async () => (await den()).status === "online" && f.record(id).state === "active", "back after restart");

    // Removing a server ends its games, a paused one included, with no result.
    await f.api(`/api/games/servers/${f.server.id}/pause`, { method: "POST", body: "{}" });
    assert.equal((await f.api(`/api/servers/${f.server.id}`, { method: "DELETE" })).status, 200);
    await until(() => f.record(id).state === "interrupted", "removal ends the paused game");
    assert.equal(f.record(id).outcome, null);
    assert.deepEqual((await view()).servers.map(s => s.id), [other.server.id]);
  } finally { await f.close(); }
});

test("a paused game whose server record is gone ends on the next sweep, even without the removal hook", async () => {
  const f = await fixture();
  try {
    const bridge = f.connect();
    await f.online(f.server.id);
    const launched = await f.api("/api/games", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), request_id: "self_hosted_orphan_01", server_id: f.server.id }) }).then(r => r.json());
    const id = launched.game.id as string;
    await until(() => f.record(id).state === "active", "active");
    // A fault pause while the server stays online is not the owner's pause.
    const fault = f.record(id); fault.state = "paused"; fault.pause = "native_unavailable"; fault.consumers_stopped = true;
    f.db.prepare("UPDATE game_launches SET record_json=? WHERE id=?").run(JSON.stringify(fault), id);
    assert.deepEqual(await f.api(`/api/games/servers/${f.server.id}/pause`, { method: "POST", body: "{}" }).then(r => r.json()), { paused: 0 });
    assert.equal(f.record(id).pause, "native_unavailable");
    fault.state = "active"; fault.pause = null; fault.consumers_stopped = false;
    f.db.prepare("UPDATE game_launches SET record_json=? WHERE id=?").run(JSON.stringify(fault), id);
    await until(() => f.record(id).state === "active", "active again");

    assert.deepEqual(await f.api(`/api/games/servers/${f.server.id}/pause`, { method: "POST", body: "{}" }).then(r => r.json()), { paused: 1 });
    await bridge.stop();
    await new Promise(r => setTimeout(r, 120));
    assert.equal(f.record(id).state, "paused");
    // The server row disappears without the removal hook (an interrupted removal).
    f.db.prepare("DELETE FROM game_servers WHERE id=?").run(f.server.id);
    await until(() => f.record(id).state === "interrupted", "the sweep ends the orphaned game");
    assert.equal(f.record(id).outcome, null);

    // A new launch is no longer blocked by it.
    const other = f.pair("Laptop"); f.connect(other.key);
    await f.online(other.server.id);
    const next = await f.api("/api/games", { method: "POST", body: JSON.stringify({ deck_id: f.deck, expected_revision: f.revision(), request_id: "self_hosted_orphan_02", server_id: other.server.id }) });
    assert.equal(next.status, 200);
  } finally { await f.close(); }
});

const RELEASE: ServerRelease = { build: "a".repeat(40), release: 2_000, url: `https://github.com/joCaldwell/mtg-ecosystem/releases/download/server-${"a".repeat(12)}/multiverse-server-linux-x64.tar.gz`, sha256: "c".repeat(64), bytes: 1000 };

test("after hello the site says whether this build needs the download, and the server keeps only a newer offer", async () => {
  for (const qualified of [false, true]) {
    const f = await fixture({}, { qualified, release: RELEASE });
    try {
      const bridge = f.connect();
      await f.online(f.server.id);
      await until(() => f.updates.length === 1, "update");
      assert.deepEqual(f.updates, [qualified ? [false, null] : [true, RELEASE]]);
      // The Servers page reads the same offer.
      const [row] = (await f.api("/api/games/servers").then(r => r.json()) as GameServersView).servers;
      assert.deepEqual([row!.status, row!.needed_version], qualified ? ["online", null] : ["update_required", "aaaaaaaaaaaa"]);
      await bridge.stop();
    } finally { await f.close(); }
  }
  const running = { release: 1_000 } as PackagedBuild;
  assert.deepEqual(installableOffer(true, RELEASE, running), RELEASE);
  // No longer required (the site approved this build), none published, not
  // newer (a rollback), or run from a checkout: nothing stays installable.
  for (const [required, release, current] of [[false, RELEASE, running], [true, null, running], [true, RELEASE, { release: 2_000 }], [true, RELEASE, { release: 3_000 }], [true, RELEASE, undefined]] as const)
    assert.equal(installableOffer(required, release, current as PackagedBuild | undefined), null);
});

test("a release offer names this repository's download for exactly its build", () => {
  assert.deepEqual(parseRelease(RELEASE), RELEASE);
  assert.doesNotThrow(currentServerRelease, "server/release.json is null or a release");
  assert.deepEqual(parseRelease({ ...RELEASE, extra: 1 }), RELEASE);
  for (const bad of [null, "x", { ...RELEASE, build: "A".repeat(40) }, { ...RELEASE, sha256: "c".repeat(63) }, { ...RELEASE, bytes: 0 }, { ...RELEASE, bytes: 1.5 },
    { ...RELEASE, bytes: 2 ** 30 }, { ...RELEASE, release: 0 }, { ...RELEASE, release: undefined }, { ...RELEASE, url: RELEASE.url.replace("server-aaaaaaaaaaaa", "server-bbbbbbbbbbbb") },
    { ...RELEASE, url: RELEASE.url.replace("joCaldwell", "someone") }, { ...RELEASE, url: RELEASE.url.replace("https:", "http:") }])
    assert.equal(parseRelease(bad), null, JSON.stringify(bad));
});

const sha = (bytes: string | Buffer) => createHash("sha256").update(bytes).digest("hex");
/** A download like scripts/server-release.mjs builds: ustar, with build.json
 * listing every file. `tamper` edits the tree after build.json is written. */
function pack(dir: string, name: string, build: string, release: number, marker: string, tamper?: (root: string) => void, tarArgs: string[] = []) {
  const root = join(dir, name, "multiverse-server");
  mkdirSync(join(root, "bin"), { recursive: true });
  writeFileSync(join(root, "marker"), marker); writeFileSync(join(root, "bin/mtg-server"), `engine ${marker}`);
  const files = ["bin/mtg-server", "marker"].map(path => ({ path, sha256: sha(readFileSync(join(root, path))) }));
  writeFileSync(join(root, "build.json"), JSON.stringify({ build, release, identity, payload_sha256: payloadDigest(files), node: "26.11.1", files }));
  tamper?.(root);
  execFileSync("tar", ["--format=ustar", ...tarArgs, "-czf", join(dir, `${name}.tgz`), "-C", join(dir, name), "multiverse-server"]);
  return readFileSync(join(dir, `${name}.tgz`));
}

test("an update installs only a newer download whose checksum the site gave and whose files match build.json", async () => {
  const dir = mkdtempSync(join(tmpdir(), "mv-update-"));
  const build = "d".repeat(40);
  const archives = new Map<string, Buffer>([
    ["good", pack(dir, "good", build, 2_000, "new")],
    ["link", pack(dir, "link", build, 2_000, "new", root => symlinkSync("/etc/passwd", join(root, "extra")))],
    ["extra", pack(dir, "extra", build, 2_000, "new", root => writeFileSync(join(root, "extra"), "x"))],
    ["edited", pack(dir, "edited", build, 2_000, "new", root => writeFileSync(join(root, "marker"), "evil"))],
    ["dotdot", pack(dir, "dotdot", build, 2_000, "new", undefined, ["-P", "--transform", "s,^multiverse-server/marker,multiverse-server/../marker,"])],
    ["gnu", pack(dir, "gnu", build, 2_000, "new", undefined, ["--format=gnu"])],
  ]);
  const http = createServer((req, res) => res.end(archives.get(req.url!.slice(1, -7))));
  await new Promise<void>(resolve => http.listen(0, "127.0.0.1", resolve));
  const address = http.address(); assert.ok(address && typeof address !== "string");
  const offer = (name: string) => ({ build, release: 2_000, url: `http://127.0.0.1:${address.port}/${name}.tar.gz`, sha256: sha(archives.get(name)!), bytes: archives.get(name)!.length });
  const old = pack(dir, "installed", "c".repeat(40), 1_000, "old");
  const root = join(dir, "multiverse-server");
  execFileSync("tar", ["-xzf", join(dir, "installed.tgz"), "-C", dir]);
  assert.ok(old.length > 0);
  const current = verifyInstall(root);
  try {
    const good = offer("good");
    for (const [wrong, why] of [[{ sha256: "0".repeat(64) }, /does not match/], [{ bytes: good.bytes - 1 }, /larger/], [{ build: "e".repeat(40) }, /different build/],
      [{ release: 1_000 }, /not newer/], [offer("link"), /link or special/], [offer("extra"), /does not list/], [offer("edited"), /marker does not match/],
      [offer("dotdot"), /unexpected path/], [offer("gnu"), /corrupt tar header|link or special/]] as const) {
      await assert.rejects(installRelease(root, current, { ...good, ...wrong }, AbortSignal.timeout(5_000), () => {}), why);
      assert.equal(readFileSync(join(root, "marker"), "utf8"), "old");
    }
    assert.equal(await installRelease(root, current, good, AbortSignal.timeout(5_000), () => {}), null);
    assert.equal(readFileSync(join(root, "marker"), "utf8"), "new");
    assert.equal(verifyInstall(root).release, 2_000);
    assert.ok(!existsSync(join(dir, ".multiverse-server-previous")) && !existsSync(join(dir, ".multiverse-server-dddddddddddd")));
    // publish reads the same build.json from the archive's bytes.
    assert.equal(verifyPackage(readArchive(archives.get("good")!)).build, build);
  } finally { http.close(); rmSync(dir, { recursive: true, force: true }); }
});

test("updates and servers exclude each other per install, whatever their data directory", async () => {
  const dir = mkdtempSync(join(tmpdir(), "mv-lock-"));
  const root = join(dir, "multiverse-server");
  mkdirSync(root);
  const other = spawn(process.execPath, ["-e", "setTimeout(() => {}, 30000)"], { stdio: "ignore" });
  try {
    const state = join(dir, ".multiverse-server-state");
    // A server from this install (another --data) blocks an update.
    const unmark = markRunning(root); assert.ok(unmark); unmark();
    mkdirSync(join(state, "running"), { recursive: true }); writeFileSync(join(state, "running", String(other.pid)), String(other.pid));
    assert.throws(() => lockInstall(root), /Stop the Multiverse Server/);
    rmSync(join(state, "running", String(other.pid)));
    // A dead server's mark is ignored; the lock then excludes a second update
    // and a server start until it is released.
    writeFileSync(join(state, "running", "999999999"), "999999999");
    const unlock = lockInstall(root);
    assert.ok(!existsSync(join(state, "running", "999999999")));
    writeFileSync(join(state, "update.lock"), String(other.pid));
    assert.throws(() => lockInstall(root), /Another update/);
    assert.equal(markRunning(root), null);
    writeFileSync(join(state, "update.lock"), String(process.pid)); unlock();
    assert.ok(!existsSync(join(state, "update.lock")));
    assert.ok(markRunning(root));
  } finally { other.kill(); rmSync(dir, { recursive: true, force: true }); }
});
