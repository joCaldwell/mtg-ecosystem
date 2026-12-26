import { openGame } from "../shared/open-game.ts";
import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import { applicationPorts, GAME_ROUTES, type Actor, type FrozenLobby } from "@mtg-ecosystem/deck-builder/application";
import { createGameCoordinator } from "../server/games.ts";
import { gameApplication } from "../server/index.ts";
import type { GameIdentity, GameServerAdapters, HostGame, NativeGameAdapter, NativeGameStatus, SeatPlayer } from "../shared/contracts.ts";
import { accountInfo, deleteAccount, exportAccount } from "../../deck-builder/src/accounts.ts";
import { OWNER, agent } from "../../deck-builder/test/actors.ts";
import { applyChanges } from "../../deck-builder/src/deck/membership.ts";
import { createDeck } from "../../deck-builder/src/deck/service.ts";
import { testDb } from "../../deck-builder/test/helpers.ts";
import { lobbyDeck } from "../server/playable.ts";
import { standInLobby } from "./lobby-port.ts";
import { recordingOf } from "./recording.ts";

const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "fixture-engine", server_build_id: "fixture-server" };
const SERVER = "5".repeat(32), LOBBY = "1".repeat(32), REQUEST = "shared_request_0001";
const bearer = (seat: number) => String(seat).repeat(64);
/** A host with their own server, a guest, and a lobby of the two and as many bots. */
function fixture(bots = 0) {
  const db = testDb();
  const person = (handle: string): Actor => ({ user_id: Number(db.prepare("INSERT INTO users(handle, display_name) VALUES (?, ?)").run(handle, `${handle} signs in`).lastInsertRowid), via: "ui", label: "ui" });
  const guest = person("maya"), stranger = person("sam");
  db.prepare("INSERT INTO game_servers(id,user_id,name,key_hash,platform,version) VALUES(?,?,'Desktop','k','linux','1')").run(SERVER, OWNER.user_id);
  const { ports, lobby, set: change } = standInLobby(applicationPorts(db), { id: LOBBY, server_id: SERVER, revision: 4, state: "open", ended: 0,
    seats: [{ seat: 0, user_id: OWNER.user_id, handle: "josh", deck: { precon: 98 } }, { seat: 1, user_id: guest.user_id, handle: "maya", deck: { precon: 98 } },
      ...Array.from({ length: bots }, (_, n) => ({ seat: n + 2, bot: true as const, deck: { precon: 98 } }))] });
  // The game plays everything but Counterspell and Sol Ring.
  const list = { sha256: "", body: Buffer.alloc(0), ids: new Set(["id-atraxa", "id-forest", "id-rampant"]) };
  const deckOf = (who: Actor, card: string, quantity = 1) => {
    const id = createDeck(db, who, `${who === guest ? "Maya" : "Josh"} secret brew ${card}`, { category: "paper" });
    applyChanges(db, who, id, [{ action: "add", oracle_id: "id-atraxa", role: "commander" }, { action: "add", oracle_id: card, quantity }, { action: "add", oracle_id: "id-forest", quantity: 99 - quantity }], { kind: "edit" });
    return { deck_id: id, revision: (db.prepare("SELECT revision FROM decks WHERE id=?").get(id) as { revision: number }).revision };
  };
  const sit = (seat: FrozenLobby["seats"][number]) => { change({ seats: lobby().seats.map(old => old.seat === seat.seat ? seat : old) }); };
  const ensured: HostGame[] = [], stops: string[] = [];
  let clock = 1_000_000, online = true, wait: ((signal: AbortSignal) => Promise<void>) | undefined;
  let status: NativeGameStatus = { identity, consumers: Array(bots).fill("running"), people: [0, 1].map(seat => ({ seat, waiting_since: null, clock_expired: false, out: false })), rule_fault: false, limit_stop: null, outcome: null, catalog_sha256: "c".repeat(64) };
  // What the host does with a seat change (game-server worker/seats.rs), and each one that had an effect.
  const handed = new Map<number, SeatPlayer>(), changed: string[] = [];
  let lost = false;
  const adapter: NativeGameAdapter = {
    async changeSeat({ seat, change }) {
      const now = handed.get(seat) ?? { player: "person", changes: 0 }, person = status.people.find(person => person.seat === seat)!;
      if (person.out && change.to !== "bot") return { state: "out", ...now };
      if (change.changes !== now.changes || change.to === now.player || change.waiting_since !== null && change.waiting_since !== person.waiting_since) return { state: "stale", ...now };
      const next = { player: change.to, changes: now.changes + 1 };
      handed.set(seat, next); changed.push(`${seat} ${change.to}`);
      status = { ...status, people: status.people.map(person => person.seat === seat ? { ...person, waiting_since: null, clock_expired: false } : person) };
      if (lost) { lost = false; throw new Error("the answer is lost"); }
      return { state: "changed", ...next };
    },
    identity, lifecycle_qualified: true,
    async admit(_format, decks) { return { state: "supported", identity, decks }; },
    async checkBoard() { throw new Error("no board"); }, async board() { throw new Error("no board"); }, async lastAnswer() { return 1; },
    async ensure(game) { ensured.push(game); },
    async status() { return { ...status, people: status.people.map(person => ({ ...person, ...(handed.has(person.seat) && { handed: handed.get(person.seat)! }) })) }; },
    async stop(_game, reason) { stops.push(reason); },
    async proxy({ seat, request }, signal) {
      if (request.authorization !== `Bearer ${bearer(seat)}` && request.path !== "/client-config.json") throw new Error("not this seat's bearer");
      await wait?.(signal);
      return { status: 200, body: JSON.stringify(request.method === "POST" ? { status: "accepted" } : { seat }) };
    },
    async humanBootstrap({ seat }) { return `seat ${seat}`; },
    validateHumanBootstrap: (bytes, { seat }) => bytes === `seat ${seat}`,
  };
  const servers: GameServerAdapters = {
    adapter: () => online ? adapter : undefined, browser_session_qualified: () => online, restart: () => false, onServerChange() {},
    status: () => ({ status: online ? "online" : "offline", engine_build_id: null, needed_version: null }),
  };
  const open = () => createGameCoordinator(ports, { servers, native: adapter, browser_session_qualified: true, operation_timeout_ms: 200, now: () => clock, lobbyDeck: (user, choice) => {
    const deck = lobbyDeck(ports, list, user, choice);
    return deck && "precon" in choice ? { ...deck, check: { state: "playable" } } : deck;
  } });
  const start = (games = coordinator, request_id = REQUEST) => games.startShared(OWNER, { lobby_id: LOBBY, revision: lobby().revision, request_id });
  const coordinator = open();
  return { changed, lose: () => { lost = true; }, db, guest, stranger, deckOf, sit, list, lobby, change, ensured, stops, adapter, servers, ports, coordinator, open, start,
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

test("two people and two bots play: an own deck goes as agreed, or the start says whose changed, and nobody else learns of it", async () => {
  const f = fixture(2);
  try {
    const chosen = f.deckOf(f.guest, "id-counterspell"), told = lobbyDeck(f.ports, f.list, f.guest.user_id, chosen)!;
    assert.equal(lobbyDeck(f.ports, f.list, OWNER.user_id, chosen), undefined);
    assert.doesNotMatch(JSON.stringify([told.shown, told.works]), /secret|Counterspell|id-/);
    assert.ok(told.check.state === "lands");
    const { replacements } = told.check, maya = { seat: 1, user_id: f.guest.user_id, handle: "maya", deck: chosen };
    assert.deepEqual(replacements, [{ oracle_id: "id-counterspell", name: "Counterspell", quantity: 1, land: "Plains" }]);
    // Not agreed to, not theirs, or edited since: refused before the host's server hears of any deck.
    const admit = f.adapter.admit; let asked = 0;
    f.adapter.admit = async (...call) => { asked++; return admit(...call); };
    f.sit(maya);
    assert.deepEqual(await f.start(), { problem: { kind: "changed", seat: 1 } });
    f.sit({ seat: 0, user_id: OWNER.user_id, handle: "josh", deck: chosen });
    assert.deepEqual(await f.start(), { problem: { kind: "changed", seat: 0 } });
    f.sit({ seat: 0, user_id: OWNER.user_id, handle: "josh", deck: { precon: 98 } }); f.sit({ ...maya, replacements });
    const edit = (action: "add" | "cut") => applyChanges(f.db, f.guest, chosen.deck_id, [{ action, oracle_id: "id-rampant" }], { kind: "edit" });
    edit("add");
    assert.deepEqual(await f.start(), { problem: { kind: "changed", seat: 1 } });
    assert.equal(asked, 0);
    edit("cut");
    const { revision } = f.db.prepare("SELECT revision FROM decks WHERE id=?").get(chosen.deck_id) as { revision: number };
    f.sit({ ...maya, deck: { ...chosen, revision }, replacements });
    // The host refuses a card the site thought playable: its owner alone is told which.
    f.adapter.admit = async () => ({ state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 1, unplayable: [{ oracle_id: "id-forest", name: "Forest", reasons: [] }] });
    assert.deepEqual(await f.start(), { problem: { kind: "deck", seat: 1 } });
    assert.deepEqual(f.lobby().refused?.cards, [{ oracle_id: "id-forest", name: "Forest" }]);
    // A bot plays one of the host's decks, never a guest's.
    f.sit({ seat: 3, bot: true, deck: { ...chosen, revision } });
    assert.deepEqual(await f.start(), { problem: { kind: "changed", seat: 3 } });
    f.sit({ seat: 3, bot: true, deck: f.deckOf(OWNER, "id-rampant", 2) });
    assert.deepEqual(await f.start(), { problem: { kind: "deck", seat: 3 } });
    f.sit({ seat: 3, bot: true, deck: f.deckOf(OWNER, "id-solring") });
    const fills: unknown[] = [];
    f.adapter.admit = async (...call) => { 
      fills.push(call[1].map(deck => deck.fill));
      return { state: "supported", identity, decks: call[1].map(deck => ({ cards: deck.fill ? deck.cards.map(card => card.oracle_id === "id-solring" ? { ...card, oracle_id: "id-llanowar" } : card) : deck.cards })) };
    };
    const { id } = await f.playing(), sent = f.ensured.at(-1)!;
    assert.deepEqual(fills, [[false, false, true, true]]);
    assert.deepEqual(sent.modes, ["person", "person", "bot", "bot"]);
    assert.deepEqual(sent.decks![1]!.cards.map(card => [card.oracle_id, card.quantity]).sort(), [["bc71ebf6-2056-41f7-be35-b2e5c34afa99", 1], ["id-atraxa", 1], ["id-forest", 98]]);
    assert.equal(sent.decks![3]!.cards.some(card => card.oracle_id === "id-solring"), false);
    const theirs = await f.coordinator.savedView(OWNER, id), own = await f.coordinator.savedView(f.guest, id);
    assert.deepEqual(own.deck, { deck_id: chosen.deck_id, revision });
    assert.doesNotMatch(JSON.stringify(own), /Josh secret|Sol Ring|id-solring/);
    assert.doesNotMatch(JSON.stringify(exportAccount(f.db, OWNER)), /Maya secret|Counterspell|id-counterspell/);
    assert.deepEqual([theirs.lobby_id, theirs.seats.map(seat => seat.handle)], [LOBBY, ["josh", "maya", null, null]]);
    assert.doesNotMatch(JSON.stringify([theirs, sent]), /secret|Counterspell|"deck_id"|"user_id"/);
  } finally { await f.close(); }
});

test("whoever is out of a game of three stays its spectator while it runs, and may play elsewhere", async () => {
  const f = fixture(4);
  try {
    f.sit({ seat: 2, user_id: f.stranger.user_id, handle: "sam", deck: { precon: 98 } });
    const games = f.coordinator, people = (out: number) => [0, 1, 2].map(seat => ({ seat, waiting_since: seat === 2 ? 3 : null, clock_expired: false, out: seat === out }));
    f.set({ people: people(-1), consumers: Array(3).fill("running") });
    const { id } = await f.playing();
    f.advance(5_000);
    assert.equal((await games.savedView(OWNER, id)).seats[2]!.waited_ms, 5_000);
    await assert.rejects(games.launch(f.guest, DEFAULT_FORMAT, [{ precon: 98 }, { precon: 98 }], "solo_request_00001"), { status: 409 });
    await games.pauseServer(OWNER, SERVER);
    f.advance(60_000); await games.resume(OWNER, id); f.advance(1_000);
    assert.equal((await games.savedView(OWNER, id)).seats[2]!.waited_ms, 6_000);
    // The others aren't told that a miracle is being decided (CR 702.94a).
    f.set({ people: people(-1).map(person => ({ ...person, hidden: true as const, waiting_since: person.waiting_since && 4 })) }); await games.tick();
    assert.equal((await games.savedView(OWNER, id)).seats[2]!.waited_ms, undefined);
    // A guest and a bot lose through play. The server goes away before the next sweep.
    const players = [0, 1, 2, 3, 4, 5].map(player => ({ player, status: [1, 3].includes(player) ? "left" : "live" }));
    const proxy = f.adapter.proxy;
    f.adapter.proxy = async () => ({ status: 200, body: JSON.stringify({ entries: [{ publication: { kind: "view_replaced", observation: { view: { players, turn: { round: 4 } } } } }] }) });
    await games.nativeProxy(OWNER, id, poll(id, 0));
    f.adapter.proxy = proxy;
    assert.deepEqual((await games.get(OWNER, id)).out_round, { 1: 4, 3: 4 });
    // A separate seat concedes just before the outage.
    await games.nativeProxy(f.stranger, id, { method: "POST", path: `/v1/matches/${id}/commands`, body: JSON.stringify({ command: { kind: "concede" } }), authorization: `Bearer ${bearer(2)}` });
    f.away(true); await games.tick(); await games.tick();
    assert.deepEqual([(await games.savedView(OWNER, id)).state, (await games.savedView(OWNER, id)).seats[1]!.outcome], ["paused", "lost"]);
    await assert.rejects(games.leaveGame(f.guest, id), { status: 409 });
    f.away(false); f.set({ people: people(1) }); await games.tick();
    const { state, seats } = await games.savedView(OWNER, id);
    assert.deepEqual([state, seats.map(seat => seat.outcome)], ["active", [null, "lost", "lost", "lost", null, null]]);
    assert.equal(JSON.parse((await games.nativeProxy(f.guest, id, poll(id, 1))).body).seat, 1);
    // Their leaving is no reason to end it for the others.
    f.away(true); await games.tick();
    await assert.rejects(games.leaveGame(f.guest, id), { status: 409 });
    f.away(false); await games.tick();
    assert.deepEqual([openGame([await games.savedView(f.guest, id)]), openGame([await games.savedView(OWNER, id)])?.id], [undefined, id]);
    const solo = await games.launch(f.guest, DEFAULT_FORMAT, [{ precon: 98 }, { precon: 98 }], "solo_request_00001").catch(error => error.message);
    assert.doesNotMatch(JSON.stringify(solo), /already|open game/);
    f.set({ outcome: { kind: "draw" }, people: people(0) }); await games.tick();
    assert.deepEqual((await games.savedView(OWNER, id)).seats.map(s => s.outcome), ["draw", "lost", "lost", "lost", "draw", "draw"]);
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
    const body = { again: id, request_id: "another_request_01", lobby_id: "2".repeat(32), revision: 4, cursor: "1", decision_token: "x", title: "Friday", seat: 1, changes: 0, say: "hello" };
    const look = async () => {
      // The seat a call is for comes from the account, whatever bearer it brings.
      assert.equal((await ask(f.guest, "GET", `/api/games/${id}`)).status, 200);
      const view = JSON.parse((await ask(f.guest, "GET", "/api/games")).body).games[0];
      assert.deepEqual([view.viewer, view.owner, view.server, view.seats.map((s: { handle: string }) => s.handle)], [1, false, undefined, ["josh", "maya"]]);
    };
    // One's own record before one's part is over: nothing saved to read yet, and invalid replay/round bodies are refused.
    const early: Record<string, number> = { "GET /api/games/:id/replay": 404, "POST /api/games/:id/replay": 400, "POST /api/games/:id/rounds": 400 };
    // Nothing here ends the game: the rows that do are asked last.
    const rows = Object.entries(GAME_ROUTES).filter(([name]) => !["start", "list", "servers", "server_pause", "server_restart", "leave", "end", "remove"].includes(name));
    for (const [name, { path, callers, in_shared_game }] of [...rows, ...Object.entries(GAME_ROUTES).filter(([name]) => name === "leave"), ...Object.entries(GAME_ROUTES).filter(([name]) => name === "end")]) for (const method of GAME_ROUTES[name as keyof typeof GAME_ROUTES].method.split("|")) {
      if (name === "native" && method === "POST") continue;
      const url = name === "native" ? native : path.replace(":id", id), may = (who: string) => (callers as readonly string[]).includes(who);
      if (name === "leave") await look();
      const seen = [];
      for (const who of [f.guest, f.stranger, null, agent("agent")]) seen.push((await ask(who, method, url, body)).status);
      seen.unshift((await ask(OWNER, method, url, body)).status);
      // The last to leave has ended it.
      const answer = in_shared_game ?? early[`${method} ${path}`];
      const guest = answer ?? (may("guest") ? 200 : 404), host = answer ?? (may("host") ? name === "end" ? 409 : 200 : 404);
      assert.deepEqual(seen, [host, guest, 404, 401, 403], `${method} ${path}`);
    }
    assert.equal((await ask(OWNER, "POST", "/api/games/shared", body)).status, 404);
    // A host who left keeps what their server's game needs, and has no seat.
    for (const [path, status] of [["", 200], ["/recap", 200], ["/seat", 404], ["/pass", 404], ["/say", 404], ["/leave", 404]] as const)
      assert.equal((await ask(OWNER, path && path !== "/recap" ? "POST" : "GET", `/api/games/${id}${path}`, body)).status, status, path);
    assert.equal((await ask(OWNER, "GET", native)).status, 404);
    // Whoever left is a stranger from then on, but for their own record.
    assert.deepEqual(JSON.parse((await ask(f.guest, "GET", "/api/games")).body).games, []);
    for (const [name, { method, path }] of rows) if (!["recap", "title", "rounds"].includes(name)) assert.equal((await ask(f.guest, method.split("|")[0]!, name === "native" ? native : path.replace(":id", id), body)).status, 404, path);
  } finally {
    await app.close(); await f.close();
    if (saved === undefined) delete process.env.DECKBUILDER_PUBLIC_ORIGIN; else process.env.DECKBUILDER_PUBLIC_ORIGIN = saved;
  }
});

/** Three people and a bot. */
async function three() {
  const f = fixture(2);
  f.sit({ seat: 2, user_id: f.stranger.user_id, handle: "sam", deck: { precon: 98 } });
  const people = (change: (seat: number) => object = () => ({})) => f.set({ people: [0, 1, 2].map(seat => ({ seat, waiting_since: null, clock_expired: false, out: false, ...change(seat) })) });
  people(); f.set({ consumers: ["running"] });
  const { id } = await f.playing(), seat = async (who: Actor, at: number) => (await f.coordinator.savedView(who, id)).seats[at]!;
  /** Everybody but Maya's browser asks for something. */
  const others = async () => { for (const [who, at] of [[OWNER, 0], [f.stranger, 2]] as const) await f.coordinator.nativeProxy(who, id, poll(id, at)); };
  return { ...f, id, people, seat, others, games: f.coordinator };
}

test("after two minutes away the others may pass for somebody, until they are back in the same game", async () => {
  const f = await three();
  try {
    const { games, id } = f, press = (who = OWNER, changes = 0) => games.passFor(who, id, { seat: 1, changes });
    await games.nativeProxy(f.guest, id, poll(id, 1));
    f.advance(119_999); await f.others();
    assert.deepEqual([(await f.seat(OWNER, 1)).away_ms, (await f.seat(OWNER, 1)).can_pass, (await press()).passed], [119_999, undefined, false]);
    f.advance(1);
    assert.deepEqual([(await f.seat(OWNER, 1)).can_pass, (await f.seat(OWNER, 2)).can_pass], [true, undefined]);
    // A decision of hers the site has not read yet changes nothing; two press at once and the host is asked for one change.
    f.people(seat => seat === 1 ? { waiting_since: 7 } : {}); await games.tick();
    f.people(seat => seat === 1 ? { waiting_since: 9 } : {});
    const [one, two] = await Promise.all([press(), press(f.stranger)]);
    assert.deepEqual([one.passed, two.passed, f.changed], [true, true, ["1 passive"]]);
    const { played_by, changes, can_pass, waited_ms } = await f.seat(OWNER, 1);
    assert.deepEqual([played_by, changes, can_pass, waited_ms], ["passive", 1, undefined, undefined]);
    // It has no end of its own, and the site starting again changes nothing.
    f.advance(40 * 60_000); await games.tick();
    const { state } = await games.get(OWNER, id);
    assert.deepEqual([state, f.changed.length], ["active", 1]);
    assert.equal((await games.humanSeat(f.guest, id)).back_from, "passive");
    assert.equal((await games.humanSeat(f.guest, id)).back_from, undefined);
    assert.deepEqual([(await f.seat(OWNER, 1)).played_by, (await f.seat(OWNER, 1)).online, (await f.seat(f.guest, 1)).changes], [undefined, true, 2]);
    // A press from before she came back is about another absence.
    f.advance(120_000); await f.others();
    assert.equal((await press()).passed, false);
    // The host's answer is lost: its next status tells, and nothing happens twice.
    f.lose();
    await assert.rejects(press(OWNER, 2), { status: 503 });
    await games.tick();
    assert.equal((await f.seat(OWNER, 1)).played_by, "passive");
    assert.equal((await press(f.stranger, 2)).passed, true);
    assert.deepEqual(f.changed, ["1 passive", "1 person", "1 passive"]);
    // Whoever presses is out by the time the host is asked again: nothing comes of it.
    await games.humanSeat(f.guest, id); f.advance(120_000); await f.others();
    f.people(seat => seat === 1 ? { waiting_since: 11 } : {}); await games.tick();
    f.people(seat => seat === 1 ? { waiting_since: 12 } : { out: seat === 2 });
    assert.deepEqual([(await press(f.stranger, 4)).passed, f.changed.length], [false, 4]);
    // Passed for is not playing: with the others out, nobody is left.
    assert.equal((await press(OWNER, 4)).passed, true);
    f.people(seat => ({ out: seat !== 1 })); await games.tick();
    const over = await games.get(OWNER, id);
    assert.deepEqual([over.state, over.pause], ["interrupted", "person_gone"]);
  } finally { await f.close(); }
});

test("whoever is gone for good leaves a bot, and the game ends only when no person plays", async () => {
  for (const way of ["leaves", "removed", "clock", "time"] as const) {
    const f = await three();
    try {
      const { games, id } = f, late = way === "clock" || way === "time";
      if (way === "leaves") {
        // Even at a final limit, the guest can leave and play elsewhere.
        f.set({ limit_stop: "stopped" }); await games.tick();
        const last = await games.leaveGame(f.guest, id);
        assert.deepEqual([last.state, last.seats[1]!.gone, last.seats[1]!.played_by], ["active", true, "bot"]);
        const status = f.adapter.status;
        f.adapter.status = async (game, signal) => {
          const table = await status(game, signal);
          return game.id === id ? table : { ...table, limit_stop: null, people: table.people.slice(0, 1) };
        };
        const solo = await games.launch(f.guest, DEFAULT_FORMAT, [{ precon: 98 }, { precon: 98 }], "solo_request_00001");
        assert.deepEqual([solo.game?.state, (await games.savedView(OWNER, id)).limit_stop], ["active", "stopped"]);
      } else if (way === "removed") {
        // Her open poll ends with the sweep, and tells her nothing.
        let entered!: () => void;
        const holding = new Promise<void>(resolve => { entered = resolve; });
        f.hold(signal => { entered(); return new Promise((_, reject) => { signal.addEventListener("abort", () => reject(new Error("cut"))); }); });
        const refused = assert.rejects(games.nativeProxy(f.guest, id, poll(id, 1)), { status: 404 });
        await holding; f.hold(undefined);
        f.db.prepare("UPDATE game_people SET revoked_at=1 WHERE seat=1").run();
        await assert.rejects(games.humanSeat(f.guest, id), { status: 404 });
        // A host that is updating keeps the game, and gets its bot later.
        const { browser_session_qualified } = f.servers; f.servers.browser_session_qualified = () => false;
        await games.tick(); await refused;
        assert.deepEqual([(await games.get(OWNER, id)).state, f.changed], ["active", []]);
        f.servers.browser_session_qualified = browser_session_qualified; await games.tick();
      } else {
        f.people(seat => seat === 1 ? { waiting_since: 5, clock_expired: way === "clock" } : {}); await games.tick();
        if (way === "time") { f.advance(31 * 60_000); await games.tick(); }
      }
      const { played_by, gone } = await f.seat(OWNER, 1);
      assert.deepEqual([(await games.get(OWNER, id)).state, played_by, gone, f.changed, f.stops, f.lobby().ended], ["active", "bot", late ? undefined : true, ["1 bot"], [], 0], way);
      // Only somebody whose time ran out may come back.
      if (late) { assert.equal((await games.humanSeat(f.guest, id)).back_from, "bot"); await games.leaveGame(f.guest, id); }
      else await assert.rejects(async () => games.savedView(f.guest, id), { status: 404 });
      // The host leaves: the game stays theirs to run, the seat does not.
      const left = await games.leaveGame(OWNER, id);
      assert.deepEqual([left.left, left.state, (await games.savedView(OWNER, id)).left, (await games.list(OWNER)).length], [true, "active", true, 1]);
      for (const refused of [games.humanSeat(OWNER, id), games.nativeProxy(OWNER, id, poll(id, 0)), games.passFor(OWNER, id, { seat: 2, changes: 0 })]) await assert.rejects(refused, { status: 404 });
      await games.pauseServer(OWNER, SERVER);
      const resumed = await games.resume(OWNER, id);
      assert.deepEqual([resumed.game?.state, resumed.opening], ["active", undefined]);
      // Then the last person: their time runs out, or they go.
      if (late) { f.people(seat => seat === 2 ? { clock_expired: true } : {}); await games.tick(); } else await games.leaveGame(f.stranger, id);
      const over = await games.get(OWNER, id);
      assert.deepEqual([over.state, over.pause, over.pause_seat, over.outcome, f.stops.at(-1)], ["interrupted", late ? "human_timeout" : "person_gone", 2, null, over.pause]);
      assert.ok(f.lobby().ended > 0);
    } finally { await f.close(); }
  }
});

test("a result the host has told stands, whoever left, paused or ended the game meanwhile", async () => {
  for (const act of ["removed", "end", "pause"]) {
    const f = fixture();
    try {
      const { id } = await f.playing(), games = f.coordinator;
      f.set({ outcome: { kind: "win", winner: 1 } });
      if (act === "removed") { f.db.prepare("UPDATE game_people SET revoked_at=1").run(); await games.tick(); }
      if (act === "pause") await games.pauseServer(OWNER, SERVER);
      if (act !== "removed") await assert.rejects(games.endGame(OWNER, id), { status: 409 });
      assert.deepEqual((await games.get(OWNER, id)).outcome, { kind: "win", winner: 1 });
    } finally { await f.close(); }
  }
  // While the host's server is away the last one to leave ends it, and the server hears of that when it is back.
  const f = fixture();
  try {
    const { id } = await f.playing(), games = f.coordinator;
    f.away(true); await games.tick();
    assert.equal((await games.leaveGame(f.guest, id)).state, "paused");
    assert.deepEqual((await games.leaveGame(OWNER, id)).pause, "person_gone");
    f.away(false); await games.tick();
    assert.deepEqual([f.stops, f.changed], [["person_gone"], []]);
  } finally { await f.close(); }
});

test("phrases and nudges stay in memory, respect limits, hide secret waits and stop when someone leaves", async () => {
  const f = await three();
  try {
    const { games, id } = f, read = async (who: Actor) => (await games.savedView(who, id)).signals ?? [];
    // Unknown phrase or free text is 400; seat always comes from the signed-in caller.
    await assert.rejects(games.say(OWNER, id, "free text"), { status: 400 });
    assert.deepEqual(await games.say(f.guest, id, "hello"), { sent: true });
    assert.equal((await read(f.guest)).length, 0);
    const seen = await read(OWNER);
    assert.deepEqual(seen.map(({ seat, say }) => ({ seat, say })), [{ seat: 1, say: "hello" }]);
    assert.deepEqual(await read(f.stranger), seen);
    // Rate limit: 1 in 3s and 10 in 1 minute; a new phrase replaces the old and expires at 10s.
    assert.deepEqual(await games.say(f.guest, id, "nice"), { sent: false });
    f.advance(3_000);
    assert.deepEqual(await games.say(f.guest, id, "nice"), { sent: true });
    assert.deepEqual((await read(OWNER)).map(({ seat, say }) => ({ seat, say })), [{ seat: 1, say: "nice" }]);
    f.advance(10_000);
    assert.deepEqual(await read(OWNER), []);
    for (let i = 2; i < 10; i++) { f.advance(3_000); assert.deepEqual(await games.say(f.guest, id, "oops"), { sent: true }); }
    f.advance(3_000);
    assert.deepEqual(await games.say(f.guest, id, "thinking"), { sent: false });
    // Hidden wait (>=30s) and short visible wait (<30s) give the exact same refusal and spend no cooldown.
    f.people(seat => seat === 1 ? { waiting_since: 1, hidden: true } : {}); await games.tick();
    f.advance(35_000);
    const hiddenRefusal = await games.say(OWNER, id, "nudge");
    f.people(seat => seat === 1 ? { waiting_since: 2 } : {}); await games.tick();
    f.advance(29_999);
    const shortRefusal = await games.say(OWNER, id, "nudge");
    assert.deepEqual([hiddenRefusal, shortRefusal], [{ sent: false }, { sent: false }]);
    // At 30s, every visibly awaited person is nudged, and only they receive it; 1-minute cooldown holds.
    f.people(seat => seat !== 0 ? { waiting_since: 3 } : {}); await games.tick();
    f.advance(30_000);
    assert.deepEqual(await games.say(OWNER, id, "nudge"), { sent: true });
    assert.deepEqual((await read(f.guest)).map(({ seat, say }) => ({ seat, say })), [{ seat: 0, say: "nudge" }]);
    assert.deepEqual((await read(f.stranger)).map(({ seat, say }) => ({ seat, say })), [{ seat: 0, say: "nudge" }]);
    assert.deepEqual(await read(OWNER), []);
    assert.deepEqual(await games.say(OWNER, id, "nudge"), { sent: false });
    // Someone who left can't speak and gets nothing; an out player watching may still speak, also while paused and for 2m after the end.
    await games.leaveGame(f.stranger, id);
    await assert.rejects(games.say(f.stranger, id, "hello"), { status: 404 });
    f.advance(60_000);
    f.people(seat => seat === 1 ? { out: true } : {}); await games.tick();
    f.away(true); await games.tick();
    assert.deepEqual(await games.say(f.guest, id, "thinking"), { sent: true });
    assert.deepEqual((await read(OWNER)).map(({ seat, say }) => ({ seat, say })), [{ seat: 1, say: "thinking" }]);
    f.away(false); f.set({ outcome: { kind: "win", winner: 0 } }); await games.tick();
    f.advance(3_000);
    assert.deepEqual(await games.say(f.guest, id, "gg"), { sent: true });
    assert.deepEqual((await read(OWNER)).map(({ seat, say }) => ({ seat, say })), [{ seat: 1, say: "gg" }]);
    f.advance(2 * 60_000);
    assert.deepEqual(await games.say(f.guest, id, "gg"), { sent: false });
  } finally { await f.close(); }
});

test("everybody keeps their own part of a game with friends: seat, result, rounds and replay, whoever leaves and when the host's account is gone", async () => {
  const f = await three(), { games, id, db } = f, maya = f.guest, sam = f.stranger;
  const upload = (who: Actor, seat: number, last: number, outcome: object | null = null) => games.saveReplay(who, id, recordingOf(id, seat, last, outcome), false);
  const line = async (who: Actor) => { const [item] = await games.history(who); return item && [item.viewer, item.result, item.outcome]; };
  const refused = (work: Promise<unknown>, status: number) => assert.rejects(work, { status });
  try {
    await games.recordRounds(maya, id, [{ round: 1, cursor: "2", seats: [{ seat: 1, life: 7, out: false }] }]);
    // Mid-game checkpoints save for the player's own seat, stay hidden from history/recap/export until done, and never reveal outcomes.
    assert.deepEqual(await upload(maya, 1, 3), { saved: true, kept: false });
    assert.equal((await games.recap(maya, id)).replay, undefined);
    assert.deepEqual(exportAccount(db, maya).tables.game_replays, []);
    await refused(upload(maya, 1, 3, { outcome: "draw" }), 409);
    // The host's name for the game stays theirs, also where it was once saved with the game.
    await games.renameGame(OWNER, id, "Private"); db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.title','Private')").run();
    const titles = async (who: Actor) => [(await games.savedView(who, id)).title, (await games.views(who, await games.list(who)))[0]!.title];
    assert.deepEqual([await titles(maya), await titles(OWNER)], [[undefined, undefined], ["Private", "Private"]]);
    await assert.rejects(games.passFor(OWNER, id, { seat: 9, changes: 0 })); await games.passFor(OWNER, id, { seat: 1, changes: 0 }).catch(() => {});
    assert.deepEqual([await titles(maya), db.prepare("SELECT count(*) n FROM game_launches WHERE record_json LIKE '%Private%'").get()!.n], [[undefined, undefined], 0]);
    await games.renameGame(OWNER, id, "");
    // Sam is out and watches on, Maya leaves: both keep what they saw, a longer recording instead of a shorter one.
    f.people(seat => ({ out: seat === 2 })); await games.tick();
    assert.deepEqual([await line(sam), await line(maya), await line(OWNER)], [[2, "lost", null], undefined, undefined]);
    await games.leaveGame(maya, id);
    assert.deepEqual([await upload(sam, 2, 3), await upload(sam, 2, 4), await upload(sam, 2, 3), await upload(maya, 1, 3)].map(answer => answer.saved), [true, true, false, true]);
    // Of the game that goes on nobody learns anything: any claim of a result gets one answer, and the recap tells only of oneself.
    for (const claim of [{ outcome: "draw" }, { outcome: "win", player: 0 }, "nonsense"]) for (const [who, seat] of [[maya, 1], [sam, 2]] as const) await refused(upload(who, seat, 5, claim as object), 409);
    const { game } = await games.recap(maya, id);
    assert.deepEqual([game.state, game.pause, game.seats.map(seat => seat.outcome), game.seats.map(seat => seat.handle), game.seats.flatMap(({ seat, gone }) => gone ? [seat] : [])], ["active", null, [null, null, null, null], ["owner", "maya", "sam", null], [1]]);
    // Nobody reaches or writes another person's, the host and an upload for their seat included.
    await refused(upload(sam, 1, 9), 400);
    await refused(games.getReplay(OWNER, id), 404);
    assert.deepEqual([(await games.recap(OWNER, id)).rounds, (await games.recap(sam, id)).rounds, (await games.recap(maya, id)).rounds.length], [[], [], 1]);
    // The bot wins in the seat Maya left, which is nobody's win; the others lost.
    f.set({ outcome: { kind: "win", winner: 1 } }); await games.tick();
    const won = { kind: "win", winner: 1 };
    assert.deepEqual([await line(maya), await line(sam), await line(OWNER)], [[1, null, won], [2, "lost", won], [0, "lost", won]]);
    await refused(upload(OWNER, 0, 5, { outcome: "draw" }), 400);
    // The same steps once more, now with the result; after that they are kept as they are.
    const withResult = () => upload(OWNER, 0, 5, { outcome: "win", player: 1 });
    assert.deepEqual([(await upload(OWNER, 0, 5)).saved, (await withResult()).saved, (await withResult()).saved], [true, true, false]);
    // Whole is up to the end, or up to where one gave up the seat; being out of the game is no such end.
    await upload(sam, 2, 9); await upload(maya, 1, 4);
    assert.deepEqual([(await games.recap(sam, id)).replay?.partial, (await games.recap(maya, id)).replay?.partial], [true, false]);
    await games.renameGame(maya, id, "Friday");
    assert.deepEqual([(await games.recap(maya, id)).item.title, (await games.recap(OWNER, id)).item.title], ["Friday", null]);
    // An export has one's own record, without the numbers of the others' accounts; the host's deletion and closed account leave it whole.
    const exported = exportAccount(db, maya).tables;
    assert.deepEqual([exported.game_records!.length, exported.game_replays!.length], [1, 1]);
    assert.doesNotMatch(JSON.stringify(exported.game_records), /person|owner|sam/);
    f.advance(60_000); await games.tick(); await games.removeGame(OWNER, id);
    assert.deepEqual([await line(OWNER), await line(maya), db.prepare("SELECT count(*) n FROM game_replays").get()!.n], [undefined, [1, null, won], 2]);
    db.prepare("INSERT INTO users(handle,display_name,is_admin) VALUES('admin','admin',1)").run();
    deleteAccount(db, OWNER, accountInfo(db, OWNER).handle);
    const after = await games.recap(maya, id);
    assert.deepEqual([after.game.seats.map(seat => seat.handle), after.rounds.length, after.replay?.rounds, after.game.owner], [["deleted_account", "maya", "sam", null], 1, [0, 1, 2], false]);
    assert.equal(JSON.parse((await games.getReplay(maya, id)).json).read.viewer, 1);
    // Removing it takes one's own away and no more.
    await games.removeGame(maya, id);
    assert.deepEqual([await line(maya), await line(sam)], [undefined, [2, "lost", won]]);
    await refused(games.getReplay(maya, id), 404);
  } finally { await f.close(); }
});

test("a game its host ends, or that goes with their account, ends in everybody's history without a result, and a draw leaves an earlier loss, a bot's too", async () => {
  for (const way of ["ends", "account", "draw"] as const) {
    const f = await three(), { games, id, db } = f;
    try {
      f.people(seat => ({ out: seat === 2 })); await games.tick();
      if (way === "ends") await games.endGame(OWNER, id);
      else if (way === "draw") {
        f.set({ departures: [{ seat: 3, round: 4 }] }); await games.tick();
        f.set({ outcome: { kind: "draw" } }); await games.tick();
        assert.deepEqual((await games.recap(OWNER, id)).game.seats.map(seat => seat.outcome), ["draw", "draw", "lost", "lost"]);
      }
      else { db.prepare("INSERT INTO users(handle,display_name,is_admin) VALUES('admin','admin',1)").run(); deleteAccount(db, OWNER, accountInfo(db, OWNER).handle); }
      const { item, game } = await games.recap(f.guest, id), [mine] = await games.history(f.guest), [sams] = await games.history(f.stranger);
      assert.deepEqual([game.state, game.pause, mine!.result, sams!.result, item.seats[0]!.handle],
        way === "draw" ? ["completed", null, "draw", "lost", "owner"] : ["interrupted", way === "ends" ? "owner_ended" : "person_gone", null, "lost", way === "ends" ? "owner" : "deleted_account"], way);
      assert.equal((await games.saveReplay(f.guest, id, recordingOf(id, 1, 3, null), false)).saved, true);
    } finally { await f.close(); }
  }
});

test("a loss the site hears of once the game is over still counts, but not for whoever had left", async () => {
  const f = await three(), { games, id } = f, proxy = f.adapter.proxy!;
  try {
    // Sam leaves and the host ends the game while a read is on its way that shows both guests out.
    f.adapter.proxy = async () => {
      await games.leaveGame(f.stranger, id); await games.endGame(OWNER, id);
      const players = [0, 1, 2, 3].map(player => ({ player, status: [1, 2].includes(player) ? "left" : "live" }));
      return { status: 200, body: JSON.stringify({ entries: [{ publication: { kind: "view_replaced", observation: { view: { players, turn: { round: 4 } } } } }] }) };
    };
    await games.nativeProxy(OWNER, id, poll(id, 0)).catch(() => {});
    f.adapter.proxy = proxy;
    const mine = async (who: Actor) => (await games.history(who)).map(item => item.result);
    assert.deepEqual([await mine(OWNER), await mine(f.guest), await mine(f.stranger)], [[null], ["lost"], [null]]);
    assert.equal((await games.recap(OWNER, id)).game.seats[1]!.outcome, "lost");
  } finally { await f.close(); }
});
