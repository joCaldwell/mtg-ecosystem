import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { applicationPorts, GAME_ROUTES, type Actor } from "@mtg-ecosystem/deck-builder/application";
import { createGameCoordinator } from "../server/games.ts";
import { gameApplication } from "../server/index.ts";
import type { GameIdentity, GameServerAdapters, HostGame, NativeGameAdapter, NativeGameStatus } from "../shared/contracts.ts";
import { exportAccount } from "../../deck-builder/src/accounts.ts";
import { OWNER, agent } from "../../deck-builder/test/actors.ts";
import { testDb } from "../../deck-builder/test/helpers.ts";
import { standInLobby } from "./lobby-port.ts";

const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "fixture-engine", server_build_id: "fixture-server" };
const SERVER = "5".repeat(32), LOBBY = "1".repeat(32), REQUEST = "shared_request_0001";
const bearer = (seat: number) => String(seat).repeat(64);
/** A host with their own server, a guest, and a lobby of the two. */
function fixture() {
  const db = testDb();
  const person = (handle: string): Actor => ({ user_id: Number(db.prepare("INSERT INTO users(handle, display_name) VALUES (?, ?)").run(handle, `${handle} signs in`).lastInsertRowid), via: "ui", label: "ui" });
  const guest = person("maya"), stranger = person("sam");
  db.prepare("INSERT INTO game_servers(id,user_id,name,key_hash,platform,version) VALUES(?,?,'Desktop','k','linux','1')").run(SERVER, OWNER.user_id);
  const { ports, lobby, set: change } = standInLobby(applicationPorts(db), { id: LOBBY, server_id: SERVER, revision: 4, state: "open", ended: 0,
    seats: [{ seat: 0, user_id: OWNER.user_id, handle: "josh", deck: { precon: 98 } }, { seat: 1, user_id: guest.user_id, handle: "maya", deck: { precon: 98 } }] });
  const ensured: HostGame[] = [], stops: string[] = [];
  let clock = 1_000_000, online = true, wait: ((signal: AbortSignal) => Promise<void>) | undefined;
  let status: NativeGameStatus = { identity, consumers: [], people: [0, 1].map(seat => ({ seat, waiting_since: null, clock_expired: false, out: false })), rule_fault: false, limit_stop: null, outcome: null, catalog_sha256: "c".repeat(64) };
  const adapter: NativeGameAdapter = {
    identity, lifecycle_qualified: true,
    async admit(_format, decks) { return { state: "supported", identity, decks: decks.map(d => d.cards) }; },
    async checkBoard() { throw new Error("no board"); }, async board() { throw new Error("no board"); }, async lastAnswer() { return 1; },
    async ensure(game) { ensured.push(game); },
    async status() { return status; },
    async stop(_game, reason) { stops.push(reason); },
    async proxy({ seat, request }, signal) {
      if (request.authorization !== `Bearer ${bearer(seat)}` && request.path !== "/client-config.json") throw new Error("not this seat's bearer");
      await wait?.(signal);
      return { status: 200, body: JSON.stringify({ seat }) };
    },
    async humanBootstrap({ seat }) { return `seat ${seat}`; },
    validateHumanBootstrap: (bytes, { seat }) => bytes === `seat ${seat}`,
  };
  const servers: GameServerAdapters = {
    adapter: () => online ? adapter : undefined, browser_session_qualified: () => online, restart: () => false, onServerChange() {},
    status: () => ({ status: online ? "online" : "offline", engine_build_id: null, needed_version: null }),
  };
  const open = () => createGameCoordinator(ports, { servers, native: adapter, browser_session_qualified: true, operation_timeout_ms: 200, now: () => clock });
  const start = (games = coordinator, request_id = REQUEST) => games.startShared(OWNER, { lobby_id: LOBBY, revision: lobby().revision, request_id });
  const coordinator = open();
  return { db, guest, stranger, lobby, change, ensured, stops, adapter, servers, ports, coordinator, open, start,
    playing: async () => { const started = await start(); assert.ok("game" in started); return started.game; },
    set: (next: Partial<NativeGameStatus>) => { status = { ...status, ...next }; }, away: (gone: boolean) => { online = !gone; },
    hold: (work: typeof wait) => { wait = work; }, advance: (ms: number) => { clock += ms; },
    close: async () => { await coordinator.close(); db.close(); } };
}
const poll = (id: string, seat: number) => ({ method: "GET" as const, path: `/v1/matches/${id}/events?after=1&limit=32&wait_ms=20000`, body: "", authorization: `Bearer ${bearer(seat)}` });

test("a lobby starts one game: a refused start gives it back, a retry and a crash find the same game", async () => {
  const f = fixture();
  try {
    f.away(true);
    assert.deepEqual(await f.start(), { problem: { kind: "server_offline" } });
    assert.deepEqual([f.lobby().state, f.lobby().revision], ["open", 5]);
    f.away(false);
    const admit = f.adapter.admit;
    f.adapter.admit = async () => ({ state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 1 });
    assert.deepEqual(await f.start(), { problem: { kind: "deck", seat: 1 } });
    assert.deepEqual([f.lobby().state, f.lobby().revision], ["open", 6]);
    // The table changes while the server looks at the decks.
    f.adapter.admit = async (format, decks, signal) => { f.change({ revision: f.lobby().revision + 1 }); return admit(format, decks, signal); };
    assert.deepEqual(await f.start(), { problem: { kind: "changed" } });
    assert.deepEqual([f.ensured.length, f.db.prepare("SELECT count(*) n FROM game_people").get()!.n], [0, 0]);
    f.change({ state: "open" }); f.adapter.admit = admit;
    // Neither of two requests at once, nor one after a crash before the host answered, makes another.
    f.adapter.ensure = async game => { f.ensured.push(game); throw new Error("the site stops here"); };
    const [one, two] = await Promise.all([f.start(), f.start()]);
    assert.ok("game" in one && "game" in two);
    assert.equal(one.game.id, two.game.id);
    await f.coordinator.close();
    f.adapter.ensure = async game => { f.ensured.push(game); };
    const again = f.open(), found = await f.start(again);
    assert.ok("game" in found);
    assert.deepEqual([found.game.id, found.game.state, f.lobby().game_id], [one.game.id, "active", one.game.id]);
    assert.deepEqual([...new Set(f.ensured.map(game => game.id))], [one.game.id]);
    assert.doesNotMatch(JSON.stringify(f.ensured), /josh|maya|user_id/);
    // Asking once more does not undo the host's pause, and a game that stands still is left alone.
    await again.pauseServer(OWNER, SERVER);
    const stopped = f.stops.length, asked = await f.start(again);
    assert.ok("game" in asked);
    assert.equal(asked.game.pause, "owner_paused");
    f.adapter.identity = { ...identity, engine_build_id: "newer-engine" };
    await again.tick(); await again.tick();
    assert.equal(f.stops.length, stopped);
    f.adapter.identity = identity;
    // Nobody in it starts another game meanwhile.
    for (const who of [OWNER, f.guest]) await assert.rejects(again.launch(who, DEFAULT_FORMAT, [{ precon: 98 }, { precon: 98 }], "solo_request_00001"), { status: 409 });
    // An account's export has its own seat and nothing of the others.
    assert.doesNotMatch(JSON.stringify(exportAccount(f.db, f.guest)), /josh|oracle_id":"[^"]+","role":"commander/);
    assert.doesNotMatch(JSON.stringify(exportAccount(f.db, OWNER).tables), /maya/);
    await again.close();
  } finally { await f.close(); }
});

test("everybody gets their own seat and nobody else's, as the route table says", async () => {
  const { createApp } = await import("../../deck-builder/src/app.ts");
  const f = fixture(), saved = process.env.DECKBUILDER_PUBLIC_ORIGIN;
  process.env.DECKBUILDER_PUBLIC_ORIGIN = "http://127.0.0.1:8787";
  let current: Actor | null = OWNER;
  const { id } = await f.playing();
  const app = createApp(f.db, { mode: "hosted", resolveUiActor: () => current, application: () => {
    const extension = gameApplication({})(f.ports);
    return { ...extension, matches: url => url.pathname.startsWith("/api/games"), handle: request => handle(request), close: async () => {} };
  } });
  const { handleGameRequest } = await import("../server/routes.ts");
  const handle = (request: Parameters<typeof handleGameRequest>[2]) => handleGameRequest(f.coordinator, { list: async () => null, ports: f.ports }, request);
  try {
    await new Promise<void>(resolve => app.server.listen(0, "127.0.0.1", resolve));
    const address = app.server.address(); assert.ok(address && typeof address !== "string");
    const base = `http://127.0.0.1:${address.port}`; process.env.DECKBUILDER_PUBLIC_ORIGIN = base;
    const ask = async (who: Actor | null, method: string, path: string, body: object = {}, seat = who === f.guest ? 1 : 0) => {
      current = who;
      const response = await fetch(base + path, { method, headers: { "Content-Type": "application/json", Origin: base, ...(path.includes("/native/") && { Authorization: `Bearer ${bearer(seat)}` }) }, ...(method === "POST" && !path.includes("/native/") && { body: JSON.stringify(body) }) });
      return { status: response.status, body: await response.text() };
    };
    const native = `/api/games/${id}/native/v1/matches/${id}/resume`;
    const body = { again: id, request_id: "another_request_01", lobby_id: "2".repeat(32), revision: 4, cursor: "1", decision_token: "x", title: "Friday" };
    // Nothing here ends the game: the rows that do are asked last.
    const rows = Object.entries(GAME_ROUTES).filter(([name]) => !["start", "list", "servers", "server_pause", "server_restart", "end", "remove"].includes(name));
    for (const [name, { path, callers, in_shared_game }] of [...rows, ...Object.entries(GAME_ROUTES).filter(([name]) => name === "end")]) for (const method of GAME_ROUTES[name as keyof typeof GAME_ROUTES].method.split("|")) {
      if (name === "native" && method === "POST") continue;
      const url = name === "native" ? native : path.replace(":id", id), may = (who: string) => (callers as readonly string[]).includes(who);
      const seen = [];
      for (const who of [f.guest, f.stranger, null, agent("agent")]) seen.push((await ask(who, method, url, body)).status);
      seen.unshift((await ask(OWNER, method, url, body)).status);
      const guest = in_shared_game ?? (may("guest") ? name === "leave" ? 409 : 200 : 404), host = in_shared_game ?? (may("host") ? 200 : 404);
      assert.deepEqual(seen, [host, guest, 404, 401, 403], `${method} ${path}`);
    }
    assert.equal((await ask(OWNER, "POST", "/api/games/shared", body)).status, 404);
    // The seat a call is for comes from the account, whatever bearer it brings.
    assert.equal((await ask(f.guest, "GET", `/api/games/${id}`)).status, 200);
    const view = JSON.parse((await ask(f.guest, "GET", "/api/games")).body).games[0];
    assert.deepEqual([view.viewer, view.owner, view.title, view.server, view.seats.map((s: { handle: string }) => s.handle)], [1, false, undefined, undefined, ["josh", "maya"]]);
    assert.deepEqual(Object.keys(JSON.parse((await ask(f.guest, "GET", `/api/games/${id}/recap`)).body)), ["shared", "id", "seats"]);
    // Whoever was removed is a stranger from then on.
    f.db.prepare("UPDATE game_people SET revoked_at=1 WHERE seat=1").run();
    for (const [name, { method, path }] of rows) assert.equal((await ask(f.guest, method.split("|")[0]!, name === "native" ? native : path.replace(":id", id), body)).status, 404, path);
  } finally {
    await app.close(); await f.close();
    if (saved === undefined) delete process.env.DECKBUILDER_PUBLIC_ORIGIN; else process.env.DECKBUILDER_PUBLIC_ORIGIN = saved;
  }
});

test("a person removed during a held poll gets 404 at the next sweep, and the game ends without a result", async () => {
  const f = fixture();
  try {
    const { id } = await f.playing(), games = f.coordinator;
    assert.equal(JSON.parse((await games.nativeProxy(f.guest, id, poll(id, 1))).body).seat, 1);
    assert.equal((await games.humanSeat(f.guest, id)).bootstrap_file, "seat 1");
    // Another seat's bearer opens nothing, even for somebody in the game.
    await assert.rejects(games.nativeProxy(f.guest, id, poll(id, 0)), { status: 503 });
    // Maya's browser asks again within 30 seconds, or she is away, though the poll of a lost connection is still open.
    const seen = async () => (await games.savedView(OWNER, id)).seats[1]!.online;
    let entered!: () => void;
    const holding = new Promise<void>(resolve => { entered = resolve; });
    f.hold(signal => { entered(); return new Promise((_, reject) => { signal.addEventListener("abort", () => reject(new Error("cut"))); }); });
    f.advance(40_000);
    const held = games.nativeProxy(f.guest, id, poll(id, 1)), refused = assert.rejects(held, { status: 404 });
    await holding;
    f.advance(29_000);
    assert.equal(await seen(), true);
    f.advance(1_000);
    assert.equal(await seen(), false);
    f.db.prepare("UPDATE game_people SET revoked_at=1 WHERE seat=1").run();
    await assert.rejects(games.humanSeat(f.guest, id), { status: 404 });
    await games.tick(); await refused;
    const over = await games.get(OWNER, id);
    assert.deepEqual([over.state, over.pause, over.pause_seat, over.outcome, f.stops], ["interrupted", "person_gone", 1, null, ["person_gone"]]);
    assert.ok(f.lobby().ended > 0);
  } finally { await f.close(); }
  // A result the host has told: a removal during that very sweep comes first; neither the host's pause nor End undoes it.
  for (const [removed, paused] of [[true], [false], [false, true]]) {
    const f = fixture();
    try {
      const { id } = await f.playing(), games = f.coordinator, status = f.adapter.status;
      f.set({ outcome: { kind: "win", winner: 1 } });
      if (removed) {
        f.adapter.status = async (...call) => { f.db.prepare("UPDATE game_people SET revoked_at=1 WHERE seat=1").run(); return status(...call); };
        await games.tick();
        const over = await games.get(OWNER, id);
        assert.deepEqual([over.state, over.pause, over.pause_seat, over.outcome], ["interrupted", "person_gone", 1, null]);
        continue;
      }
      if (paused) await games.pauseServer(OWNER, SERVER);
      await assert.rejects(games.endGame(OWNER, id), { status: 409 });
      assert.deepEqual((await games.get(OWNER, id)).outcome, { kind: "win", winner: 1 });
    } finally { await f.close(); }
  }
});

test("either person's clock ends the game with their seat, and a guest leaves only a game that stands still", async () => {
  for (const late of [0, 1]) {
    const f = fixture();
    try {
      const { id } = await f.playing(), games = f.coordinator;
      await assert.rejects(games.leaveGame(f.guest, id), { status: 409 });
      f.set({ people: [0, 1].map(seat => ({ seat, waiting_since: null, clock_expired: seat === late, out: false })) });
      await games.tick();
      const { state, pause, pause_seat } = await games.get(f.guest, id);
      assert.deepEqual([state, pause, pause_seat], ["interrupted", "human_timeout", late]);
    } finally { await f.close(); }
  }
  const f = fixture();
  try {
    const { id } = await f.playing(), games = f.coordinator;
    f.away(true); await games.tick();
    assert.equal((await games.get(f.guest, id)).pause, "native_unavailable");
    await assert.rejects(games.leaveGame(OWNER, id), { status: 404 });
    const left = await games.leaveGame(f.guest, id);
    assert.deepEqual([left.state, left.pause, left.pause_seat], ["interrupted", "person_gone", 1]);
    // Nothing keeps the guest from another game; the server hears of the end when it is back.
    assert.equal((await games.savedView(f.guest, id)).consumers_stopped, true);
    f.away(false); await games.tick();
    assert.deepEqual(f.stops, ["person_gone"]);
  } finally { await f.close(); }
});
