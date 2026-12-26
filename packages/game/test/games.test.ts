import { DEFAULT_FORMAT, formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { validateUploadedReplay } from "../server/replay.ts";
import { precon } from "../server/bot-decks.ts";
import { gameApplication } from "../server/index.ts";
import { playableList } from "../server/playable.ts";
import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";
import { applicationPorts, TOGETHER_ROUTES } from "@mtg-ecosystem/deck-builder/application";
import assert from "node:assert/strict";
import test from "node:test";
import { createGameCoordinator } from "../server/games.ts";
import { openGame } from "../shared/open-game.ts";
import type { StoredReplay } from "../web/src/presentation/replay-format.ts";
import { recordingOf } from "./recording.ts";
import { gameStatus } from "../web/src/hosted/status.ts";
import type { BoardStart } from "@multiverse/game-server-sdk";
import type { GameHistoryItem, GameRecap, GameCoordinatorOptions, GameDiagnosticSink, GameIdentity, HostGame, NativeGameAdapter, NativeGameStatus, Opponents } from "../shared/contracts.ts";
import { newDeck, testDb, add } from "../../deck-builder/test/helpers.ts";
import { OWNER, agent } from "../../deck-builder/test/actors.ts";
import { exportAccount, accountScopes, deleteAccount } from "../../deck-builder/src/accounts.ts";

const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "fixture-engine", server_build_id: "fixture-server" };
function fixture(diagnostic?: GameDiagnosticSink, extra: Partial<GameCoordinatorOptions> = {}) {
  const db = testDb(), id = newDeck(db);
  add(db, id, "id-atraxa", { role: "commander" }); add(db, id, "id-solring");
  const revision = () => (db.prepare("SELECT revision FROM decks WHERE id=?").get(id) as { revision: number }).revision;
  const seats = (r = revision()) => Array.from({ length: 4 }, () => ({ deck_id: id, revision: r }));
  const matches = new Set<string>(), ensured: HostGame[] = [], stops: string[] = [];
  let status: NativeGameStatus = { identity, consumers: ["running", "running", "running"], people: [{ seat: 0, waiting_since: null, clock_expired: false, out: false }], rule_fault: false, limit_stop: null, outcome: null, catalog_sha256: "c".repeat(64) };
  let admitHook: (() => void | Promise<void>) | undefined;
  let ensureHook: (() => void | Promise<void>) | undefined;
  let clock = 500, answers = 40;
  const adapter: NativeGameAdapter = {
    identity, lifecycle_qualified: true,
    async admit(_format, decks) { await admitHook?.(); return { state: "supported", identity, decks }; },
    async checkBoard() { return { state: "checked", identity, refusals: [] }; },
    async board() { throw new Error("no board"); },
    async lastAnswer() { return ++answers; }, async changeSeat() { throw new Error("nobody else to play it"); },
    async ensure(game) { ensured.push(game); matches.add(game.id); await ensureHook?.(); },
    async status() { return status; },
    async stop(_game, reason) { stops.push(reason); },
    async humanBootstrap() { return "human-seat-only"; },
    validateHumanBootstrap: bytes => bytes === "human-seat-only",
  };
  const coordinator = createGameCoordinator(applicationPorts(db), { native: adapter, diagnostic, browser_session_qualified: true, operation_timeout_ms: 15, human_think_time_ms: 100, game_lifetime_ms: 1000, now: () => clock, ...extra });
  return { db, id, revision, seats, adapter, coordinator, matches, ensured, stops, setStatus: (s: Partial<NativeGameStatus>) => { status = { ...status, ...s }; }, setAdmit: (fn: typeof admitHook) => { admitHook = fn; }, setEnsure: (fn: typeof ensureHook) => { ensureHook = fn; }, advance: (ms: number) => { clock += ms; } };
}
const key = "launch_request_0001";

test("owner and UI authority are enforced below HTTP, foreign IDs stay 404", async () => {
  const f = fixture();
  try {
    const foreign = { ...OWNER, user_id: 999 };
    await assert.rejects(f.coordinator.admission(foreign, DEFAULT_FORMAT, f.seats()), { status: 404 });
    await assert.rejects(f.coordinator.launch(agent("owner-agent"), DEFAULT_FORMAT, f.seats(), key), { status: 403 });
    await assert.rejects(f.coordinator.admission(null!, DEFAULT_FORMAT, f.seats()), { status: 401 });
    assert.equal(f.matches.size, 0);
  } finally { await f.coordinator.close(); f.db.close(); }
});

test("capture preserves Oracle roles/quantities only, excludes maybes, freezes deck across library edits", async () => {
  const f = fixture();
  try {
    f.db.prepare("UPDATE deck_cards SET quantity=3 WHERE oracle_id='id-solring'").run();
    add(f.db, f.id, "id-llanowar"); f.db.prepare("UPDATE deck_cards SET maybe=1,maybe_note='private note' WHERE oracle_id='id-llanowar'").run();
    const result = await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key);
    assert.equal(result.game?.state, "active");
    assert.deepEqual(result.game?.deck.cards, [{ oracle_id: "id-atraxa", role: "commander", quantity: 1 }, { oracle_id: "id-solring", role: "card", quantity: 3 }]);
    assert.equal(JSON.stringify(result).includes("private note"), false);
    const before = result.game!.deck;
    add(f.db, f.id, "id-seedborn");
    const resume = await f.coordinator.resume(OWNER, result.game!.id);
    assert.deepEqual(resume.game!.deck, before);
    assert.ok(accountScopes(f.db).some(s => s.table === "game_launches"));
    assert.equal(JSON.stringify(exportAccount(f.db, OWNER)).includes("human-seat-only"), false);
    const grant = await f.coordinator.humanSeat(OWNER, result.game!.id);
    assert.equal(grant.deck_id, f.id);
    assert.equal(grant.bootstrap_file, "human-seat-only");
    assert.equal(JSON.stringify(await f.coordinator.list(OWNER)).includes("human-seat-only"), false);
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("a reported game's data outlives its owner's delete and goes with the account; a foreign or two-person game is refused", async () => {
  const f = fixture(), second = { ...OWNER, user_id: 2 }, report = "report_request_0001";
  try {
    f.db.exec("INSERT INTO users(id,handle,display_name) VALUES (2,'second','Second'); UPDATE decks SET user_id=2");
    const { id } = (await f.coordinator.launch(second, DEFAULT_FORMAT, f.seats(), key)).game!;
    // Opening fixes the answer; a second Send after a lost reply is the same report.
    assert.deepEqual(await f.coordinator.report(second, id, report), { sent: false });
    for (const note of ["It stuck", "It stuck here"]) assert.deepEqual(await f.coordinator.report(second, id, report, note), { sent: true });
    assert.deepEqual(f.db.prepare("SELECT game_id,answer,note FROM game_reports").all().map(r => ({ ...r })), [{ game_id: id, answer: 41, note: "It stuck here" }]);
    await assert.rejects(f.coordinator.report(OWNER, id, "report_request_0002", ""), { status: 404 });
    await f.coordinator.endGame(second, id); await f.coordinator.tick();
    f.db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.modes[1]','person')").run();
    await assert.rejects(f.coordinator.report(second, id, "report_request_0002", ""), { status: 409 });
    await f.coordinator.removeGame(second, id); await f.coordinator.tick();
    assert.deepEqual([(await f.coordinator.list(second)).length, f.stops.includes("owner_deleted")], [0, false]);
    deleteAccount(f.db, second, "second"); await f.coordinator.tick();
    assert.equal(f.stops.filter(reason => reason === "owner_deleted").length, 1);
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("request retries and concurrent retries deduplicate; changed input conflicts", async () => {
  const f = fixture();
  try {
    const revision = f.revision();
    const launch = () => f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(revision), key, undefined, " Friday ");
    const [a, b] = await Promise.all([launch(), launch()]);
    assert.equal((await f.coordinator.savedView(OWNER, a.game!.id)).title, "Friday");
    await f.coordinator.renameGame(OWNER, a.game!.id, "Saturday");
    assert.equal(a.game!.id, b.game!.id); assert.equal(f.matches.size, 1);
    await assert.rejects(f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(revision + 1), key), { status: 409 });
    await assert.rejects(f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(revision), key + "other"), { status: 409 });
    // Original receipt remains valid after a mutable deck revision changes.
    add(f.db, f.id, "id-seedborn");
    assert.equal((await launch()).game!.id, a.game!.id);
    assert.equal((await f.coordinator.views(OWNER, await f.coordinator.list(OWNER)))[0]?.title, "Saturday");
  } finally { await f.coordinator.close(); f.db.close(); }
});

test("games of two and of six launch, and their status names exactly their seats", async () => {
  for (const [players, winner] of [[2, 1], [6, 5], [2, 2]] as const) {
    const f = fixture();
    try {
      const [seat] = f.seats(), bots = players - 1;
      f.setStatus({ consumers: Array(bots).fill("running") });
      const { id } = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, Array(players).fill(seat), key)).game!;
      assert.equal(f.ensured[0]!.decks!.length - 1, bots);
      f.setStatus({ outcome: { kind: "win", winner } }); await f.coordinator.tick();
      assert.deepEqual((await f.coordinator.get(OWNER, id)).outcome, winner < players ? { kind: "win", winner } : null);
    } finally { await f.coordinator.close(); f.db.close(); }
  }
});

test("a game has one format, which its decks, host and history share", async () => {
  const f = fixture(), pioneer = formatOf("pioneer");
  try {
    const id = newDeck(f.db); add(f.db, id, "id-forest", { quantity: 60 });
    f.db.prepare("UPDATE decks SET format='pioneer' WHERE id=?").run(id);
    const { revision } = f.db.prepare("SELECT revision FROM decks WHERE id=?").get(id) as { revision: number };
    const seats = [{ deck_id: id, revision }, { deck_id: id, revision }];
    await assert.rejects(f.coordinator.launch(OWNER, DEFAULT_FORMAT, seats, key), { status: 409 });
    await assert.rejects(f.coordinator.launch(OWNER, pioneer, [seats[0]!, f.seats()[0]!], key), { status: 409 });
    f.setStatus({ consumers: ["running"] });
    const game = (await f.coordinator.launch(OWNER, pioneer, seats, key)).game!;
    assert.deepEqual([game.state, f.ensured[0]!.format], ["active", "pioneer"]);
    f.setStatus({ outcome: { kind: "draw" }, consumers: ["stopped"] }); await f.coordinator.tick();
    assert.equal((await f.coordinator.history(OWNER))[0]?.format, "pioneer");
    assert.equal((await f.coordinator.rematch(OWNER, game.id, key + "_again")).game?.format, "pioneer");
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("player and bot seats play filled precons, and a seat's unplayable cards come back named", async () => {
  const f = fixture();
  try {
    const { precon: id, name } = precon(1)!, filled = [{ oracle_id: "id-atraxa", role: "commander" as const, quantity: 1 }];
    const seats = [{ precon: id }, { precon: id }, ...f.seats().slice(2)];
    let fills: boolean[] = [];
    f.adapter.admit = async (_format, decks) => { fills = decks.map(d => d.fill); return { state: "supported", identity, decks: decks.map(d => ({ cards: d.fill ? filled : d.cards })) }; };
    const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, seats, key)).game!;
    assert.deepEqual(fills, [true, true, false, false]);
    assert.deepEqual(game.deck, { precon: id, name, cards: filled, sha256: createHash("sha256").update(JSON.stringify(filled)).digest("hex") });
    assert.deepEqual(game.others![0], game.deck);
    await f.coordinator.endGame(OWNER, game.id);
    const [entry] = await f.coordinator.history(OWNER);
    assert.deepEqual([entry?.preconName, entry?.deckId], [name, undefined]);
    // Of a bot's deck only what is in it is named, never a card beside it.
    const inside = precon(id)!.cards[0]!.oracle_id;
    f.db.exec(`CREATE TEMP TABLE one AS SELECT * FROM cards WHERE oracle_id='id-seedborn'; UPDATE one SET oracle_id='${inside}'; INSERT INTO cards SELECT * FROM one`);
    f.adapter.admit = async () => ({ state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 1, unplayable: [inside, "id-solring"].map(oracle_id => ({ oracle_id, reasons: ["unsupported:effect"] })) });
    assert.deepEqual(await f.coordinator.admission(OWNER, DEFAULT_FORMAT, seats), { state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 1, unplayable: [{ oracle_id: inside, name: "Seedborn Muse", reasons: ["unsupported:effect"] }] });
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("a board starts a game once nothing in it is refused, and its host keeps it from then on", async () => {
  const f = fixture();
  let successor: ReturnType<typeof createGameCoordinator> | undefined;
  try {
    const board = { seats: ["private-board"] } as unknown as BoardStart, sent: unknown[] = [];
    const opponents: Opponents = ["bot", "passive", "bot"], playtestSeats = [0, 1, 3, 4], played: unknown[] = [];
    const refusals = [{ at: { seat: 0 }, code: "status_not_allowed" }, { at: { card: "banner" }, code: { remembers_choice: { asks: [{ ask: "listed", answers: [{ chosen: "word", word: "Khans" }] }] } } }] as never;
    f.adapter.checkBoard = async () => ({ state: "checked", identity, refusals });
    f.adapter.ensure = async (game, _signal, given) => { sent.push(given); played.push(game.modes.slice(1) as Opponents); if (sent.length === 1) throw new Error("away"); };
    const launch = () => f.coordinator.launchBoard(OWNER, board, opponents, playtestSeats, f.id, key);
    await assert.rejects(f.coordinator.checkBoard(agent("owner-agent"), board), { status: 403 });
    assert.deepEqual(await f.coordinator.checkBoard(OWNER, board), { state: "refused", refusals });
    assert.deepEqual(await launch(), { admission: { state: "refused", refusals } });
    assert.deepEqual(await f.coordinator.list(OWNER), []);
    f.adapter.checkBoard = async () => ({ state: "checked", identity, refusals: [] });
    // A game that ends before its host reports leaves no board behind.
    sent.push(null); f.setStatus({ consumers: [] as never });
    const stillborn = (await f.coordinator.launchBoard(OWNER, board, opponents, playtestSeats, f.id, key + "_ended")).game!;
    await f.coordinator.endGame(OWNER, stillborn.id);
    assert.equal(JSON.stringify(exportAccount(f.db, OWNER)).includes("private-board"), false);
    sent.length = 0; f.setStatus({ consumers: ["running", "running", "running"] });
    const game = (await launch()).game!;
    assert.deepEqual([game.state, game.others, "deck_id" in game.deck && game.deck.deck_id], ["paused", null, f.id]);
    await assert.rejects(f.coordinator.board(agent("owner-agent"), game.id), { status: 403 });
    await assert.rejects(f.coordinator.board({ ...OWNER, user_id: 999 }, game.id), { status: 404 });
    await assert.rejects(f.coordinator.launchBoard(OWNER, { ...board, turn: 2 } as BoardStart, opponents, playtestSeats, f.id, key), { status: 409 });
    await assert.rejects(f.coordinator.launchBoard(OWNER, board, ["bot", "bot", "bot"], playtestSeats, f.id, key), { status: 409 });
    // The host never answered, so a restarted site still has the board to send.
    await f.coordinator.close();
    successor = createGameCoordinator(applicationPorts(f.db), { native: f.adapter, browser_session_qualified: true, now: () => 500 });
    assert.equal((await successor.launchBoard(OWNER, board, opponents, playtestSeats, f.id, key)).game!.state, "active");
    assert.equal((await successor.resume(OWNER, game.id)).game!.id, game.id);
    assert.deepEqual(sent.slice(0, 2), [board, board]);
    assert.ok(sent.slice(2).every(given => given === undefined));
    for (const modes of played) assert.deepEqual(modes, opponents);
    assert.equal(JSON.stringify([await successor.list(OWNER), exportAccount(f.db, OWNER)]).includes("private-board"), false);
  } finally { await successor?.close(); await f.coordinator.close(); f.db.close(); }
});
test("uncertain create is durable and recovers the same key across coordinator restart", async () => {
  const f = fixture();
  let successor: ReturnType<typeof createGameCoordinator> | undefined;
  try {
    f.setEnsure(() => { throw new Error("operator-secret"); });
    const first = await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key);
    assert.equal(first.game!.state, "paused"); assert.equal(first.game!.pause, "native_unavailable");
    assert.equal(JSON.stringify(first).includes("operator-secret"), false);
    await f.coordinator.close(); f.setEnsure(undefined);
    successor = createGameCoordinator(applicationPorts(f.db), { native: f.adapter, browser_session_qualified: true, now: () => 500 });
    f.setAdmit(() => { throw new Error("operator-secret"); });
    assert.deepEqual((await successor.resume(OWNER, first.game!.id)).admission, { state: "unavailable", reason: "native_unavailable" });
    f.setAdmit(undefined);
    const resumed = await successor.resume(OWNER, first.game!.id);
    assert.equal(resumed.game!.state, "active"); assert.equal(f.matches.size, 1);
    assert.equal(f.ensured.every(game => game.id === first.game!.id), true);
  } finally { await successor?.close(); await f.coordinator.close(); f.db.close(); }
});
test("the game the Play page shows in place of Start is the one that blocks another launch", async () => {
  const f = fixture();
  try {
    const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    assert.equal(openGame(await f.coordinator.list(OWNER))?.id, game.id);
    await assert.rejects(f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key + "_next"), { status: 409 });
    f.setStatus({ outcome: { kind: "draw" }, consumers: ["stopped", "stopped", "stopped"] });
    await f.coordinator.tick();
    assert.equal(openGame(await f.coordinator.list(OWNER)), undefined);
    assert.notEqual((await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key + "_next")).game!.id, game.id);
  } finally { await f.coordinator.close(); f.db.close(); }
});

test("native typed completion persists and stops consumers; human clock expiry interrupts; malformed status fails closed", async () => {
  const f = fixture();
  try {
    const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    f.setStatus({ outcome: { kind: "win", winner: 2 }, consumers: ["stopped", "stopped", "stopped"] });
    await f.coordinator.tick();
    assert.deepEqual((await f.coordinator.get(OWNER, game.id)).outcome, { kind: "win", winner: 2 });
    const round = { round: 3, cursor: "10", seats: [{ seat: 0, life: 17, out: false }] };
    await f.coordinator.recordRounds(OWNER, game.id, [round]);
    await f.coordinator.recordRounds(OWNER, game.id, [{ ...round, cursor: "9", seats: [{ seat: 0, life: 25, out: false }] }]);
    await f.coordinator.renameGame(OWNER, game.id, "Friday night");
    assert.equal((await f.coordinator.history(OWNER))[0]?.title, "Friday night");
    assert.deepEqual((await f.coordinator.recap(OWNER, game.id) as GameRecap).rounds, [round]);
    await assert.rejects(f.coordinator.recordRounds(OWNER, game.id, [{ ...round, seats: [{ seat: 8, life: 17, out: false }] }]));
    // The human seat reads on until its page has the outcome, however late, then its host stops.
    const page = (entries: unknown[]) => ({ status: 200, body: JSON.stringify({ entries, next: "9", has_more: false }) });
    f.adapter.proxy = async () => page([]);
    const read = { method: "GET" as const, path: `/v1/matches/${game.id}/events?after=8`, body: "", authorization: "" };
    f.advance(5 * 60_000); await f.coordinator.tick();
    assert.equal((await f.coordinator.nativeProxy(OWNER, game.id, read)).status, 200);
    // A browser that leaves cancels its held relayed poll at once.
    const left = new AbortController();
    const held = new Promise<AbortSignal>((resolve) => { f.adapter.proxy = (_call, signal) => { resolve(signal); return new Promise((_, reject) => signal.addEventListener("abort", reject)); }; });
    const leaving = assert.rejects(f.coordinator.nativeProxy(OWNER, game.id, read, left.signal), { status: 503 });
    const signal = await held; left.abort();
    assert.ok(signal.aborted); await leaving;
    f.adapter.proxy = async () => page([{ cursor: "9", publication: { kind: "outcome", result: { outcome: "win", player: 2 } } }]);
    // An answer sent may be lost on its way: only asking from there tells it came.
    await f.coordinator.nativeProxy(OWNER, game.id, read);
    f.advance(60_000); await f.coordinator.tick();
    assert.ok(!f.stops.includes("completed"));
    await f.coordinator.nativeProxy(OWNER, game.id, { ...read, path: read.path.replace("after=8", "after=9") });
    f.advance(30_000); await f.coordinator.tick();
    assert.ok(f.stops.includes("completed"));
    await assert.rejects(f.coordinator.nativeProxy(OWNER, game.id, read), { status: 503 });
    // Of two more that nobody read to the end, a third start stops the older: a host runs two.
    const another = async (n: number) => { f.setStatus({ outcome: null, consumers: ["running", "running", "running"] }); const next = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), `${key}_${n}`)).game!; f.advance(1); return next.id; };
    const over = async (id: string) => { f.setStatus({ outcome: { kind: "draw" } }); await f.coordinator.tick(); return id; };
    const older = await over(await another(1)), newer = await over(await another(2));
    await another(3);
    assert.deepEqual([(await f.coordinator.get(OWNER, older)).consumers_stopped, (await f.coordinator.get(OWNER, newer)).consumers_stopped], [true, false]);
  } finally { await f.coordinator.close(); f.db.close(); }
  // The native clock stops its seats; that is the human's timeout, not a bot fault.
  const c = fixture();
  try {
    const game = (await c.coordinator.launch(OWNER, DEFAULT_FORMAT, c.seats(), key)).game!;
    c.setStatus({ people: [{ seat: 0, waiting_since: null, clock_expired: true, out: false }], consumers: ["failed", "failed", "failed"] });
    // A lost answer to that stop leaves the game to the next sweep.
    const stop = c.adapter.stop; c.adapter.stop = async () => { c.adapter.stop = stop; throw new Error("lost"); };
    await assert.doesNotReject(c.coordinator.resume(OWNER, game.id));
    await c.coordinator.tick();
    const ended = await c.coordinator.get(OWNER, game.id);
    assert.deepEqual([ended.state, ended.pause, ended.consumers_stopped], ["interrupted", "human_timeout", true]);
    assert.equal(c.stops.length, 1);
  } finally { await c.coordinator.close(); c.db.close(); }
  const g = fixture();
  try {
    g.setStatus({ consumers: ["running"] as unknown as NativeGameStatus["consumers"] });
    const game = (await g.coordinator.launch(OWNER, DEFAULT_FORMAT, g.seats(), key)).game!;
    assert.equal(game.state, "paused"); assert.equal(game.pause, "identity_mismatch");
  } finally { await g.coordinator.close(); g.db.close(); }
});
test("a game at a limit stays active with no think time counted, and every list says it stands still until it goes on", async () => {
  const f = fixture();
  try {
    const { id } = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    for (const [limit_stop, words] of [["paused", "Paused"], ["stopped", "Stopped"], [null, "In progress"]] as const) {
      f.setStatus({ limit_stop }); f.advance(150); await f.coordinator.tick();
      const game = await f.coordinator.get(OWNER, id);
      assert.deepEqual([game.state, game.pause, game.limit_stop ?? null, gameStatus((await f.coordinator.views(OWNER, [game]))[0]!)], ["active", null, limit_stop, words]);
    }
    assert.deepEqual(f.stops, []);
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("a reachable host's failed supervision is ridden out, then pauses as absence that the next good sweep resumes", async () => {
  const f = fixture();
  try {
    const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    const status = f.adapter.status;
    f.adapter.status = async () => { throw new Error("slow"); };
    await f.coordinator.tick(); await f.coordinator.tick();
    assert.equal((await f.coordinator.get(OWNER, game.id)).state, "active");
    await f.coordinator.tick();
    const paused = await f.coordinator.get(OWNER, game.id);
    assert.deepEqual([paused.state, paused.pause, paused.absent_since != null], ["paused", "native_unavailable", true]);
    f.adapter.status = status;
    await f.coordinator.tick();
    assert.equal((await f.coordinator.get(OWNER, game.id)).state, "active");
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("explicit resume waits for pending stop acknowledgment then reserves and restarts the same match", async () => {
  const f = fixture();
  try {
    const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    let entered!: () => void, release!: () => void;
    const started = new Promise<void>(resolve => { entered = resolve; });
    f.adapter.stop = async () => { entered(); await new Promise<void>(resolve => { release = resolve; }); };
    f.setStatus({ consumers: ["running", "failed", "running"] });
    const ticking = f.coordinator.tick(); await started;
    const ensures = f.ensured.length;
    const resuming = f.coordinator.resume(OWNER, game.id);
    for (let i = 0; i < 20; i++) await Promise.resolve();
    assert.equal(f.ensured.length, ensures);
    assert.equal((await f.coordinator.get(OWNER, game.id)).state, "paused");
    f.setStatus({ consumers: ["running", "running", "running"] });
    f.adapter.stop = async () => {};
    release(); await ticking;
    const result = await resuming;
    assert.equal(result.game!.state, "active"); assert.equal(result.game!.id, game.id);
    assert.equal(f.ensured.length, ensures + 1); assert.equal(f.matches.size, 1);
    assert.equal((await f.coordinator.get(OWNER, game.id)).state, "active");
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("native secret-bearing extras never enter admission and invalid human delivery is refused", async () => {
  const f = fixture();
  try {
    f.adapter.identity = { ...identity, operator: "operator-secret" } as GameIdentity;
    const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    assert.equal(JSON.stringify(game).includes("operator-secret"), false);
    f.adapter.validateHumanBootstrap = () => false;
    await assert.rejects(f.coordinator.humanSeat(OWNER, game.id), { status: 503 });
    f.adapter.validateHumanBootstrap = () => true;
    f.adapter.humanBootstrap = async () => { f.db.prepare("DELETE FROM game_launches WHERE id=?").run(game.id); return "human-seat-only"; };
    await assert.rejects(f.coordinator.humanSeat(OWNER, game.id), { status: 404 });
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("game HTTP endpoints require current human auth, reject cross-origin writes and release SQLite during native I/O", async () => {
  const { createApp } = await import("../../deck-builder/src/app.ts");
  const { databaseGate } = await import("../../deck-builder/src/auth-database.ts");
  const f = fixture();
  const savedOrigin = process.env.DECKBUILDER_PUBLIC_ORIGIN;
  let current: typeof OWNER | null = OWNER;
  let app: ReturnType<typeof createApp> | undefined;
  let release: (() => void) | undefined;
  try {
    process.env.DECKBUILDER_PUBLIC_ORIGIN = "http://127.0.0.1:8787";
    app = createApp(f.db, { mode: "hosted", resolveUiActor: () => current, application: gameApplication({ native: f.adapter, browser_session_qualified: false }) });
    await new Promise<void>(resolve => app!.server.listen(0, "127.0.0.1", resolve));
    const address = app.server.address(); assert.ok(address && typeof address !== "string");
    const base = `http://127.0.0.1:${address.port}`; process.env.DECKBUILDER_PUBLIC_ORIGIN = base;
    const post = (path: string, origin?: string) => fetch(base + path, { method: "POST", headers: { "Content-Type": "application/json", ...(origin ? { Origin: origin } : {}) }, body: JSON.stringify({ format: DEFAULT_FORMAT.id, seats: f.seats().map(s => ({ deck_id: s.deck_id, expected_revision: s.revision })), request_id: key }) });
    assert.equal((await post("/api/games/admission")).status, 403);
    assert.equal((await post("/api/games/admission", "http://foreign.invalid")).status, 403);
    current = null; assert.equal((await post("/api/games/admission", base)).status, 401);
    current = agent("agent"); assert.equal((await post("/api/games/admission", base)).status, 403);
    current = OWNER;
    let entered!: () => void;
    const started = new Promise<void>(resolve => { entered = resolve; });
    f.setAdmit(() => { entered(); return new Promise<void>(resolve => { release = resolve; }); });
    const pending = post("/api/games/admission", base);
    await started;
    // The shared auth query can run while the outbound native call is blocked.
    const count = await databaseGate(f.db).run(() => (f.db.prepare("SELECT count(*) n FROM users").get() as { n: number }).n);
    assert.ok(count > 0); release!();
    const response = await pending; assert.equal(response.status, 200); assert.equal(response.headers.get("cache-control"), "no-store");
    const result = await response.json(); assert.equal(result.admission.state, "supported"); assert.equal(result.admission.launch_ready, false);
    const games = await fetch(base + "/api/games").then(r => r.json()); assert.deepEqual(games.games, []);
    // Nothing to play together yet: whoever may not ask at all is told so first, everyone else that it isn't there.
    const nothing = "a".repeat(32), body = { lobby_id: nothing, request_id: key, revision: 0, server_id: nothing, players: 2, code: "a".repeat(12), cursor: "1", decision_token: "b".repeat(64) };
    const ask = async (who: typeof current, method: string, path: string) => { current = who;
      return (await fetch(base + path.replace(/:\w+/, nothing).replace("*", "client-config.json"), { method, headers: { "Content-Type": "application/json", Origin: base }, ...(method === "POST" && { body: JSON.stringify(body) }) })).status; };
    for (const { method, path, callers } of TOGETHER_ROUTES) for (const verb of method.split("|")) {
      if (["/api/games", "/api/games/servers"].includes(path) || path.endsWith("/replay") || path.endsWith("*") && verb === "POST") continue;
      const expected = callers.includes("anyone") ? [404, 404, 404] : [404, 401, 403];
      assert.deepEqual([await ask(OWNER, verb, path), await ask(null, verb, path), await ask(agent("agent"), verb, path)], expected, `${verb} ${path}`);
    }
    // A suspended account can only get out.
    f.db.prepare("UPDATE users SET standing='suspended' WHERE id=1").run();
    assert.deepEqual([await ask(OWNER, "POST", "/api/games/:id/leave"), await ask(OWNER, "POST", "/api/games/:id/end")], [404, 403]);
  } finally {
    release?.(); await app?.close(); await f.coordinator.close(); f.db.close();
    if (savedOrigin === undefined) delete process.env.DECKBUILDER_PUBLIC_ORIGIN; else process.env.DECKBUILDER_PUBLIC_ORIGIN = savedOrigin;
  }
});
test("the playable list is served only as release.json pins it, and marks the decks it admits", async () => {
  const { createApp } = await import("../../deck-builder/src/app.ts");
  const f = fixture();
  add(f.db, f.id, "id-forest", { quantity: 98 });
  const other = newDeck(f.db); add(f.db, other, "id-atraxa", { role: "commander" }); add(f.db, other, "id-counterspell"); add(f.db, other, "id-forest", { quantity: 98 });
  const pair = newDeck(f.db); add(f.db, pair, "id-atraxa", { role: "commander" }); add(f.db, pair, "id-solring", { role: "commander" }); add(f.db, pair, "id-forest", { quantity: 98 });
  const twice = newDeck(f.db); add(f.db, twice, "id-atraxa", { role: "commander", quantity: 2 }); add(f.db, twice, "id-forest", { quantity: 98 });
  const pioneer = newDeck(f.db); add(f.db, pioneer, "id-forest", { quantity: 55 }); add(f.db, pioneer, "id-solring", { quantity: 5 });
  const sideTooBig = newDeck(f.db); add(f.db, sideTooBig, "id-forest", { quantity: 60 });
  f.db.exec(`UPDATE deck_cards SET side=16 WHERE deck_id=${sideTooBig} AND oracle_id='id-forest'`);
  f.db.exec(`UPDATE decks SET format='pioneer' WHERE id IN (${pioneer}, ${sideTooBig}); UPDATE cards SET legalities=json_set(legalities,'$.pioneer','legal') WHERE oracle_id IN ('id-forest', 'id-solring')`);
  const bytes = new TextEncoder().encode(JSON.stringify({ oracle_ids: ["id-atraxa", "id-forest", "id-solring"] }));
  const asset = { url: "https://example.invalid/playable.json", sha256: createHash("sha256").update(bytes).digest("hex"), bytes: bytes.length };
  assert.equal(await playableList(asset, async () => bytes.map(b => b === 0x61 ? 0x62 : b))(), null);
  const app = createApp(f.db, { mode: "local", resolveUiActor: () => OWNER, application: gameApplication({ native: f.adapter, browser_session_qualified: false, playable: { asset, fetchBytes: async () => bytes } }) });
  try {
    await new Promise<void>(resolve => app.server.listen(0, "127.0.0.1", resolve));
    const address = app.server.address(); assert.ok(address && typeof address !== "string");
    const base = `http://127.0.0.1:${address.port}`;
    const list = await fetch(base + "/api/games/playable");
    assert.equal(list.headers.get("etag"), `"${asset.sha256}"`);
    assert.deepEqual((await list.json()).oracle_ids, ["id-atraxa", "id-forest", "id-solring"]);
    assert.equal((await fetch(base + "/api/games/playable", { headers: { "If-None-Match": `"${asset.sha256}"` } })).status, 304);
    const marked = await fetch(base + "/api/games/playable/decks").then(r => r.json());
    assert.deepEqual(marked.deck_ids, [f.id, pair]);
    assert.deepEqual(marked.blocked, [{ deck_id: other, reason: "cards", count: 1 }, { deck_id: twice, reason: "copies", count: 2 }, { deck_id: pioneer, reason: "legality", count: 1 }, { deck_id: sideTooBig, reason: "sideboard", count: 16 }]);
  } finally { await app.close(); await f.coordinator.close(); f.db.close(); }
});
test("a seat read still requires owner UI, active identity and post-I/O authority", async () => {
  for (const change of ["identity", "state", "owner", "ban"]) {
    const f = fixture();
    try {
      const game = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
      const request = { method: "GET" as const, path: `/v1/matches/${game.id}/resume`, body: "", authorization: "" };
      let calls = 0;
      f.adapter.proxy = async () => { calls++; return { status: 200, body: '{"seat":"view"}' }; };
      await assert.rejects(f.coordinator.nativeProxy({ ...OWNER, user_id: 999 }, game.id, request), { status: 404 });
      await assert.rejects(f.coordinator.nativeProxy(agent("artifact-agent"), game.id, request), { status: 403 });
      assert.equal(calls, 0);
      assert.equal((await f.coordinator.nativeProxy(OWNER, game.id, request)).status, 200);
      f.adapter.proxy = async () => {
        const current = structuredClone(game);
        if (change === "identity") current.identity.catalog_sha256 = "c".repeat(64);
        if (change === "state") current.state = "paused";
        if (change === "ban") f.db.prepare("UPDATE users SET standing='banned' WHERE id=?").run(OWNER.user_id);
        else if (change === "owner") f.db.prepare("DELETE FROM game_launches WHERE id=?").run(game.id);
        else f.db.prepare("UPDATE game_launches SET record_json=? WHERE id=?").run(JSON.stringify(current), game.id);
        return { status: 200, body: "must-not-release" };
      };
      await assert.rejects(f.coordinator.nativeProxy(OWNER, game.id, request), { status: change === "owner" || change === "ban" ? 404 : 503 });
    } finally { await f.coordinator.close(); f.db.close(); }
  }
});
test("speculative pre-creation requires all-bot opponents, seals state until launch, starts clocks at claim, and evicts on change or TTL", async () => {
  const f = fixture(undefined, { speculative_ttl_ms: 80, operation_timeout_ms: 200 });
  try {
    const specEnsures: string[] = [], claims: string[] = [];
    f.setStatus({ people: [{ seat: 0, waiting_since: 500, clock_expired: false, out: false }] });
    f.adapter.ensureWithStatus = async (game, opts) => {
      if (opts.speculative) specEnsures.push(game.id);
      f.ensured.push(game);
      return {
        status: await f.adapter.status(game, AbortSignal.timeout(100)),
        opening: { bootstrap_file: "human-seat-only", client_config: '{"v":1}', resume: '{"ok":true}' },
      };
    };
    f.adapter.claim = async id => { claims.push(id); return true; };
    const s = f.seats();
    const botSeats = (r?: number) => f.seats(r).map((seat, i) => ({ ...seat, controller: i === 0 ? "human" as const : "bot" as const }));
    // Fail-closed fairness gate: missing or non-bot opponent controllers turn speculation off.
    assert.equal((await f.coordinator.admission(OWNER, DEFAULT_FORMAT, s)).state, "supported");
    assert.equal((await f.coordinator.admission(OWNER, DEFAULT_FORMAT, [s[0], { ...s[1], controller: "human" }, { ...s[2], controller: "bot" }, { ...s[3], controller: "bot" }])).state, "supported");
    await new Promise(r => setTimeout(r, 15));
    assert.equal(specEnsures.length, 0);
    // Explicit all-bot opponents trigger background speculation, sealed off from list/get until Start.
    const bots = botSeats();
    assert.equal((await f.coordinator.admission(OWNER, DEFAULT_FORMAT, bots)).state, "supported");
    await new Promise(r => setTimeout(r, 15));
    assert.equal(specEnsures.length, 1);
    assert.deepEqual(await f.coordinator.list(OWNER), []);
    await assert.rejects(f.coordinator.get(OWNER, specEnsures[0]), { status: 404 });
    // Launch claims without a second ensure, starting created_at and the wait at claim.
    f.advance(25);
    const launched = await f.coordinator.launch(OWNER, DEFAULT_FORMAT, bots, key);
    assert.equal(launched.game!.id, specEnsures[0]);
    assert.equal(launched.game!.created_at, 525);
    assert.equal(launched.game!.waits[0]?.since, 525);
    assert.equal(launched.opening?.resume, '{"ok":true}');
    assert.equal(f.ensured.length, 1);
    assert.deepEqual(claims, [specEnsures[0]]);
    await f.coordinator.tick();
    assert.equal((await f.coordinator.get(OWNER, specEnsures[0])).waits[0]?.since, 525);
    // End game, speculate again, then verify deck change replaces and TTL evicts with owner_deleted.
    await f.coordinator.endGame(OWNER, specEnsures[0]);
    assert.equal((await f.coordinator.admission(OWNER, DEFAULT_FORMAT, bots)).state, "supported");
    await new Promise(r => setTimeout(r, 15));
    assert.equal(specEnsures.length, 2);
    add(f.db, f.id, "id-seedborn");
    assert.equal((await f.coordinator.admission(OWNER, DEFAULT_FORMAT, botSeats())).state, "supported");
    await new Promise(r => setTimeout(r, 15));
    assert.equal(specEnsures.length, 3);
    assert.equal(f.stops.filter(r => r === "owner_deleted").length, 1);
    await new Promise(r => setTimeout(r, 100));
    assert.equal(f.stops.filter(r => r === "owner_deleted").length, 2);
  } finally { await f.coordinator.close(); f.db.close(); }
});

test("the same lineup plays again from the game alone: a retry finds its game, and a refusal never describes another seat's deck", async () => {
  const f = fixture();
  try {
    const first = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    const over = async () => { f.setStatus({ outcome: { kind: "win", winner: 1 } }); await f.coordinator.tick(); f.advance(60 * 60_000); await f.coordinator.tick(); f.setStatus({ outcome: null }); };
    await over();
    const again = (await f.coordinator.rematch(OWNER, first.id, "again_request_001")).game!;
    assert.notEqual(again.id, first.id);
    assert.deepEqual([again.deck, again.others], [first.deck, first.others]);
    await over();
    const unplayable = [{ oracle_id: "id-atraxa", reasons: ["archive_missing"] }];
    // A new coordinator remembers no earlier check of these decks.
    const later = createGameCoordinator(applicationPorts(f.db), { native: f.adapter, browser_session_qualified: true, now: () => 500 });
    for (const seat of [0, 2]) {
      f.adapter.admit = async () => ({ state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat, unplayable });
      const { admission } = await later.rematch(OWNER, first.id, `again_refused_00${seat}`);
      assert.equal(admission.state === "unsupported" && !!admission.unplayable, seat === 0);
    }
    await later.close();
    f.db.prepare("UPDATE decks SET revision=revision+1 WHERE id=?").run(f.id);
    assert.equal((await f.coordinator.recap(OWNER, first.id) as GameRecap).rematch, false);
    await assert.rejects(f.coordinator.rematch(OWNER, first.id, "again_request_002"), { status: 409 });
    assert.equal((await f.coordinator.rematch(OWNER, first.id, "again_request_001")).game!.id, again.id);
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("archived replay: owner/UI boundary, late completion, untrusted rejection, non-lossy update, reopen and cascade", async () => {
  const f = fixture(), foreign = { ...OWNER, user_id: 2 };
  try {
    f.db.exec("INSERT INTO users(id,handle,display_name) VALUES (2,'other','Other')");
    const { id } = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    const packed = JSON.parse(recordingOf(id, 0, 3, { outcome: "win", player: 0 }).toString()) as StoredReplay, { objects, stack } = packed.pools;
    const gz = (p: unknown) => gzipSync(Buffer.from(JSON.stringify(p), "utf8"));
    // Active game accepts mid-game checkpoint (outcome: null), hides it from history/recap/export,
    // and still refuses any claimed outcome until host confirms completion.
    const mid: StoredReplay = { ...packed, read: { ...packed.read, next: "2", outcome: null }, steps: packed.steps.slice(0, 2) };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(mid), true), { saved: true, kept: false });
    assert.equal((await f.coordinator.recap(OWNER, id) as GameRecap).replay, undefined);
    assert.deepEqual(exportAccount(f.db, OWNER).tables.game_replays, []);
    assert.equal(JSON.parse((await f.coordinator.getReplay(OWNER, id)).json).steps.length, 2);
    await assert.rejects(f.coordinator.getReplay(foreign, id), { status: 404 });
    await assert.rejects(f.coordinator.saveReplay(OWNER, id, gz(packed), true), { status: 409 });
    // Two tabs: a partial upload at a further cursor with fewer rounds, or the same rounds and fewer steps, cannot overwrite.
    const midWithChoice: StoredReplay = { ...packed, read: { ...packed.read, next: "3", outcome: null }, steps: packed.steps, choices: [["tok-final", "Pass"]] };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(midWithChoice), true), { saved: true, kept: false });
    const poorerLater: StoredReplay = { ...packed, partial: true, read: { ...packed.read, next: "4", outcome: null },
      steps: [packed.steps[0]!, { ...packed.steps[2]!, cursor: "4" }], choices: [] };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(poorerLater), true), { saved: false, kept: true });
    // A later partial upload with MORE rounds wins even if it starts on a later round (e.g. rounds 1..3 over 0..1).
    const twoRounds: StoredReplay = { ...packed, read: { ...packed.read, next: "2", outcome: null }, steps: packed.steps.slice(0, 2), choices: [["tok-final", "Pass"]] };
    f.db.prepare("DELETE FROM game_replays WHERE game_id=?").run(id);
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(twoRounds), true), { saved: true, kept: false });
    const stepR3 = { ...packed.steps[2]!, cursor: "4", observation: { ...packed.steps[2]!.observation, view: { ...packed.steps[2]!.observation.view, turn: { ...packed.steps[2]!.observation.view.turn, round: 3, number: 4 } } } };
    const moreRoundsPartial: StoredReplay = { ...packed, partial: true, read: { ...packed.read, next: "4", outcome: null },
      steps: [packed.steps[1]!, packed.steps[2]!, stepR3], choices: [] };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(moreRoundsPartial), true), { saved: true, kept: false });
    // If the game finishes while the tab is closed, recap marks the mid-game checkpoint partial, not complete.
    f.setStatus({ outcome: { kind: "win", winner: 0 } });
    await f.coordinator.tick();
    assert.deepEqual((await f.coordinator.recap(OWNER, id) as GameRecap).replay, { rounds: [1, 2, 3], partial: true });
    // A finished partial recording is never replaced by an unfinished one, even with an extra step at the same cursor.
    const finishedPartial: StoredReplay = { ...packed, partial: true, read: { ...packed.read, next: "4" },
      steps: [packed.steps[0]!, { ...packed.steps[2]!, cursor: "4" }], choices: [] };
    f.db.prepare("DELETE FROM game_replays WHERE game_id=?").run(id);
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(finishedPartial), true), { saved: true, kept: false });
    const unfinishedMoreSteps: StoredReplay = { ...packed, partial: true, read: { ...packed.read, next: "4", outcome: null },
      steps: [packed.steps[0]!, packed.steps[1]!, { ...packed.steps[2]!, cursor: "4" }], choices: [] };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(unfinishedMoreSteps), true), { saved: false, kept: true });
    // When the fuller complete recording arrives (with the result), it replaces the checkpoint as complete.
    f.db.prepare("DELETE FROM game_replays WHERE game_id=?").run(id);
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(packed), true), { saved: true, kept: false });
    // Quiet-step thinning: an unbroken upload at a further cursor replaces an earlier one even with fewer steps or choices.
    const thinned: StoredReplay = { ...packed, read: { ...packed.read, next: "4" },
      steps: [packed.steps[0]!, { ...packed.steps[2]!, cursor: "4" }], choices: [] };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(thinned), true), { saved: true, kept: false });
    // Restore 3-step packed for remaining assertions.
    f.db.prepare("DELETE FROM game_replays WHERE game_id=?").run(id);
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(packed), true), { saved: true, kept: false });
    // The sixth player of a six-player game owns a card.
    const boardGame = { game_id: id, seat: 0, result: { state: "completed" as const, pause: null, outcome: { kind: "win" as const, winner: 0 }, out: [], bots: [] },
      facts: { format: "commander", created_at: 0, board: true as const, identity, deck: { deck_id: 1, revision: 0, cards: [] }, seats: Array.from({ length: 6 }, () => ({ commanders: [] })) } };
    const boardReplay = { ...packed, read: { ...packed.read, profile: "commander-board" }, pools: { ...packed.pools, objects: [{ ...objects[0], owner: 5 }, ...objects.slice(1)] } };
    assert.doesNotThrow(() => validateUploadedReplay(gz(boardReplay), true, boardGame));
    assert.throws(() => validateUploadedReplay(gz(packed), true, boardGame), { status: 400 });
    // Owner recap gets lightweight summary; foreign and agent calls are refused.
    assert.deepEqual((await f.coordinator.recap(OWNER, id) as GameRecap).replay, { rounds: [0, 1, 2], partial: false });
    await assert.rejects(f.coordinator.getReplay(foreign, id), { status: 404 });
    await assert.rejects(f.coordinator.saveReplay(foreign, id, gz(packed), true), { status: 404 });
    await assert.rejects(f.coordinator.getReplay(agent("a"), id), { status: 403 });
    // Reject external art URL, other-seat observation, and mismatched outcome.
    const extArt = structuredClone(packed); (extArt.cards[0]!.faces[0]! as any).image_url = "https://evil.example/a.jpg";
    await assert.rejects(f.coordinator.saveReplay(OWNER, id, gz(extArt), true), { status: 400 });
    const otherSeat = structuredClone(packed); (otherSeat.steps[0]!.observation.view as any).viewer = 1;
    await assert.rejects(f.coordinator.saveReplay(OWNER, id, gz(otherSeat), true), { status: 400 });
    const wrongWin = structuredClone(packed); (wrongWin.read as any).outcome = { outcome: "draw" };
    await assert.rejects(f.coordinator.saveReplay(OWNER, id, gz(wrongWin), true), { status: 400 });
    const badIndex = structuredClone(packed);
    Reflect.set(badIndex.steps[1]!.observation.view, "stack", [stack.length]);
    await assert.rejects(f.coordinator.saveReplay(OWNER, id, gz(badIndex), true), { status: 400 });
    // Late final decision updates cleanly; a partial upload cannot overwrite full replay.
    const withChoice: StoredReplay = { ...packed, choices: [["tok-final", "Pass"]] };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(withChoice), true), { saved: true, kept: false });
    const partialUpload: StoredReplay = { ...packed, partial: true, steps: packed.steps.slice(1) };
    assert.deepEqual(await f.coordinator.saveReplay(OWNER, id, gz(partialUpload), true), { saved: false, kept: true });
    // Verified read preserves cursors, decision token, and choices; export encodes blob cleanly.
    const stored = JSON.parse((await f.coordinator.getReplay(OWNER, id)).json) as StoredReplay;
    assert.deepEqual(stored.steps.map(s => s.cursor), ["1", "2", "3"]);
    assert.equal(stored.steps[1]!.observation.decision?.token, "tok-final");
    assert.deepEqual([stored.pools.looks, stored.steps.map(s => s.looks)], [[[objects[0].handle, "art"]], [undefined, [0], undefined]]);
    assert.deepEqual(stored.choices, [["tok-final", "Pass"]]);
    const exported = exportAccount(f.db, OWNER).tables;
    assert.equal(typeof exported.game_replays[0]!.payload, "string");
    assert.doesNotMatch(String(exported.game_launches[0]!.record_json), /others|catalog/);
    // HTTP replay route enforces owner/UI/no-store boundary and gzip round-trip.
    const { createApp } = await import("../../deck-builder/src/app.ts");
    let actor: typeof OWNER | null = OWNER;
    const app = createApp(f.db, { mode: "local", resolveUiActor: () => actor, application: gameApplication({ native: f.adapter, browser_session_qualified: false }) });
    await new Promise<void>(resolve => app.server.listen(0, "127.0.0.1", resolve));
    try {
      const addr = app.server.address(); assert.ok(addr && typeof addr !== "string");
      const base = `http://127.0.0.1:${addr.port}`;
      const printing = "01234567-89ab-cdef-0123-456789abcdef";
      f.db.prepare("UPDATE cards SET artist='Artist', image_art_crop=? WHERE oracle_id='id-atraxa'").run(`https://cards.scryfall.io/art_crop/front/0/1/${printing}.jpg?123`);
      f.db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.others[0].deck_looks',json('{}'),'$.board_looks',json('{}'),'$.board_seats',json('[]')) WHERE id=?").run(id);
      // The browser hears of the others' decks only their commanders.
      for (const path of ["", `/${id}`, "/history", `/${id}/recap`]) assert.doesNotMatch(await (await fetch(`${base}/api/games${path}`)).text(), /others|modes|sha256|looks|board_seats/, path);
      const history = await (await fetch(`${base}/api/games/history`)).json() as { games: GameHistoryItem[] };
      const recap = await (await fetch(`${base}/api/games/${id}/recap`)).json() as GameRecap;
      for (const item of [history.games[0]!, recap.item])
        assert.equal(item.seats[1]!.art[0]?.image_art_crop, `/api/card-images/private/art/front/${printing}@123`);
      const got = await fetch(`${base}/api/games/${id}/replay`);
      assert.equal(got.status, 200); assert.equal(got.headers.get("cache-control"), "no-store");
      assert.deepEqual(((await got.json()) as StoredReplay).choices, [["tok-final", "Pass"]]);
      actor = foreign; assert.equal((await fetch(`${base}/api/games/${id}/replay`)).status, 404);
      actor = agent("a"); assert.equal((await fetch(`${base}/api/games/${id}/replay`)).status, 403);
      actor = null; assert.equal((await fetch(`${base}/api/games/${id}/replay`)).status, 401);
      actor = OWNER;
      const put = await fetch(`${base}/api/games/${id}/replay`, { method: "POST", headers: { "Content-Type": "application/json", "Content-Encoding": "gzip" }, body: gz(withChoice) });
      assert.equal(put.status, 200); assert.equal(put.headers.get("cache-control"), "no-store");
      // A recording from before a required view field existed must stay out of the table.
      const older = structuredClone(withChoice);
      Reflect.deleteProperty(older.steps[1]!.observation.view, "players");
      f.db.prepare("UPDATE game_replays SET payload=? WHERE game_id=?").run(gz(older), id);
      assert.equal((await fetch(`${base}/api/games/${id}/replay`)).status, 404);
    } finally { await app.close(); }
    // Removing the game takes its replay along, and stops a host that still answers reads.
    await f.coordinator.removeGame(OWNER, id);
    assert.equal(f.db.prepare("SELECT COUNT(*) n FROM game_replays").get()!.n, 0);
  } finally { await f.coordinator.close(); f.db.close(); }
});

test("branching a finished game creates isolated practice, hides it from history/recap/reports, and cleans up only practice after final viewing", async () => {
  const f = fixture(), deletedIds: string[] = [];
  let failBranch = false;
  f.adapter.branch = async (src, dst, loc) => {
    if (failBranch) throw new Error("invalid locator");
    assert.equal(loc.game_id, src.id); assert.notEqual(dst.id, src.id);
    return { catalog_sha256: "c".repeat(64), initial_boundary: 17 };
  };
  const origStop = f.adapter.stop;
  f.adapter.stop = async (g, r, s) => { if (r === "owner_deleted") deletedIds.push(g.id); return origStop(g, r, s); };
  try {
    const src = (await f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), key)).game!;
    await assert.rejects(f.coordinator.branch(OWNER, src.id, "5", "v0-d2", "branch_req_000001"), { status: 409 });
    f.setStatus({ outcome: { kind: "win", winner: 0 } });
    await f.coordinator.tick();
    assert.equal((await f.coordinator.get(OWNER, src.id)).consumers_stopped, false);
    failBranch = true;
    const ensuredBefore = f.ensured.length;
    await assert.rejects(f.coordinator.branch(OWNER, src.id, "5", "v0-d2", "branch_req_000002"), { status: 409 });
    assert.deepEqual([f.ensured.length, (await f.coordinator.list(OWNER)).length], [ensuredBefore, 1]);
    failBranch = false; f.setStatus({ outcome: null });
    const p = (await f.coordinator.branch(OWNER, src.id, "5", "v0-d2", "branch_req_000003")).game!;
    assert.notEqual(p.id, src.id); assert.equal(p.state, "active");
    assert.deepEqual(p.practice, { game_id: src.id, cursor: "5", decision_token: "v0-d2" });
    assert.equal((await f.coordinator.get(OWNER, src.id)).consumers_stopped, true);
    await assert.rejects(f.coordinator.launch(OWNER, DEFAULT_FORMAT, f.seats(), "launch_req_blocked1"), { status: 409 });
    await assert.rejects(f.coordinator.branch(OWNER, p.id, "1", "v0-d2", "branch_req_000004"), { status: 409 });
    await assert.rejects(f.coordinator.recap(OWNER, p.id), { status: 404 });
    await assert.rejects(f.coordinator.recordRounds(OWNER, p.id, [{ round: 1, cursor: "1", seats: [{ seat: 0, life: 40, out: false }] }]), { status: 404 });
    await assert.rejects(f.coordinator.report(OWNER, p.id, "report_practice_01"), { status: 409 });
    f.setStatus({ outcome: { kind: "win", winner: 1 } });
    await f.coordinator.tick();
    assert.deepEqual((await f.coordinator.history(OWNER)).map(h => h.id), [src.id]);
    assert.equal(deletedIds.includes(p.id), false);
    // Nobody reads its end, so its host stops at the longest time.
    f.advance(10 * 60_000); await f.coordinator.tick(); await f.coordinator.tick();
    await assert.rejects(f.coordinator.get(OWNER, p.id), { status: 404 });
    assert.deepEqual([deletedIds.includes(p.id), deletedIds.includes(src.id)], [true, false]);
    assert.deepEqual((await f.coordinator.get(OWNER, src.id)).outcome, { kind: "win", winner: 0 });
    // Its owner may remove one without waiting for that.
    f.setStatus({ outcome: null });
    const again = (await f.coordinator.branch(OWNER, src.id, "5", "v0-d2", "branch_req_000005")).game!;
    await assert.rejects(f.coordinator.removeGame(OWNER, again.id), { status: 409 });
    await f.coordinator.endGame(OWNER, again.id); await f.coordinator.removeGame(OWNER, again.id);
    assert.deepEqual((await f.coordinator.list(OWNER)).map(game => game.id), [src.id]);
  } finally { await f.coordinator.close(); f.db.close(); }
});

const pioneer = formatOf("pioneer"), DECK = [{ oracle_id: "id-forest", quantity: 58 }, { oracle_id: "id-solring", quantity: 2 }], BESIDE = [{ oracle_id: "id-llanowar", quantity: 2 }, { oracle_id: "id-solring", quantity: 1 }];
/** A 60-card deck with a sideboard on both sides of a best of three. */
function matchFixture(draw: number, start: () => string = () => key) {
  const f = fixture(undefined, { draw: () => draw }), id = newDeck(f.db);
  f.db.prepare("UPDATE decks SET format='pioneer',name='Mine' WHERE id=?").run(id);
  for (const { oracle_id, quantity } of DECK) add(f.db, id, oracle_id, { quantity });
  add(f.db, id, "id-llanowar", { quantity: 1 });
  f.db.prepare("UPDATE deck_cards SET quantity=0,side=2 WHERE deck_id=? AND oracle_id='id-llanowar'").run(id);
  f.db.prepare("UPDATE deck_cards SET side=1 WHERE deck_id=? AND oracle_id='id-solring'").run(id);
  f.setStatus({ consumers: ["running"] });
  const { revision } = f.db.prepare("SELECT revision FROM decks WHERE id=?").get(id) as { revision: number };
  const pair = [{ deck_id: id, revision }, { deck_id: id, revision }];
  const over = async (outcome: NativeGameStatus["outcome"]) => { f.setStatus({ outcome }); await f.coordinator.tick(); f.setStatus({ outcome: null }); };
  return Object.assign(f, { pair, over, begin: () => f.coordinator.startMatch(OWNER, pioneer, 3, pair, start()) });
}
const swap = { deck: [{ oracle_id: "id-forest", quantity: 58 }, { oracle_id: "id-llanowar", quantity: 2 }], sideboard: [{ oracle_id: "id-solring", quantity: 3 }] };

test("a best of three: who may choose, swaps, two tabs, a restart, a late retry, a draw and the score", async () => {
  const f = matchFixture(1);
  let coordinator = f.coordinator;
  try {
    const one = (await f.begin()).game!, id = one.match!.id;
    assert.equal((await f.begin()).game!.id, one.id);
    assert.deepEqual([one.state, one.starting_player, f.ensured[0]!.starting_player], ["active", 1, 1]);
    const next = (request_id: string, after: string | null, rest: object) => coordinator.matchGame(OWNER, id, { request_id, after, ...rest });
    await assert.rejects(next("second_game_request_1", one.id, { ...swap, first: false }), { status: 409 });
    await f.over({ kind: "win", winner: 1 });
    const ring = (await coordinator.match(OWNER, id)).next!.pool!.find(card => card.oracle_id === "id-solring")!;
    assert.deepEqual([ring.name, ring.mana_cost, ring.deck, ring.sideboard], ["Sol Ring", "{1}", 2, 1]);
    // The loser chooses, and must; the cards stay exactly those registered.
    await assert.rejects(next("second_game_request_1", one.id, swap), { status: 400 });
    for (const sideboard of [[{ oracle_id: "id-solring", quantity: 2 }], [...swap.sideboard, { oracle_id: "id-seedborn", quantity: 1 }]])
      await assert.rejects(next("second_game_request_1", one.id, { ...swap, sideboard, first: false }), { status: 409 });
    f.setEnsure(() => { throw new Error("away"); });
    const tabs = await Promise.allSettled(["second_game_request_1", "second_game_request_2"].map(request => next(request, one.id, { ...swap, first: false })));
    assert.deepEqual(tabs.map(tab => tab.status).sort(), ["fulfilled", "rejected"]);
    const two = (await coordinator.match(OWNER, id)).games[1]!, asked = tabs[0]!.status === "fulfilled" ? "second_game_request_1" : "second_game_request_2";
    // The site restarts before the host ever had the game.
    await coordinator.close(); f.setEnsure(undefined);
    coordinator = f.coordinator = createGameCoordinator(applicationPorts(f.db), { native: f.adapter, browser_session_qualified: true, now: () => 520, draw: () => 0 });
    await coordinator.tick();
    const started = await coordinator.get(OWNER, two.id);
    assert.deepEqual([started.state, started.starting_player, started.deck.cards.map(c => [c.oracle_id, c.quantity])], ["active", 1, [["id-forest", 58], ["id-llanowar", 2]]]);
    await f.over({ kind: "draw" });
    // After a draw the same player chooses again, though the other went first.
    const three = (await next("third_game_request_01", two.id, { deck: DECK, sideboard: BESIDE, first: true })).game!;
    assert.equal((await next(asked, one.id, { ...swap, first: false })).game!.id, two.id);
    assert.deepEqual((await coordinator.match(OWNER, id)).games.map(game => game.id), [one.id, two.id, three.id]);
    await f.over({ kind: "win", winner: 0 });
    await assert.rejects(next("fourth_game_request_1", three.id, { ...swap, first: true }), { status: 409 });
    assert.deepEqual([await coordinator.history(OWNER), await coordinator.removeGame(OWNER, one.id).catch(error => error.status)], [[], 409]);
    const four = (await next("fourth_game_request_1", three.id, swap)).game!;
    assert.equal(four.starting_player, 1);
    await f.over({ kind: "win", winner: 0 });
    const lines = await coordinator.history(OWNER);
    assert.deepEqual(lines.map(line => [line.id, line.outcome, line.match!.closed, line.match!.wins, line.match!.games.length]), [[four.id, { kind: "win", winner: 0 }, "decided", [2, 1], 4]]);
    await assert.rejects(next("fifth_game_request_01", four.id, swap), { status: 409 });
    // Again, from the registered decks: this time the person was drawn, so no game begins before they choose.
    const again = (await coordinator.rematch(OWNER, four.id, key + "_again")).match!;
    assert.deepEqual([again.games, again.next], [[], { number: 1, after: null, choose: true, pool: null }]);
    const first = (await coordinator.matchGame(OWNER, again.id, { request_id: "first_game_request_01", after: null, first: true })).game!;
    assert.deepEqual([first.starting_player, first.deck.cards.map(c => c.quantity)], [0, [58, 2]]);
    f.db.prepare("UPDATE game_launches SET record_json=json_set(record_json,'$.consumers_stopped',json('true')) WHERE match_id=?").run(id);
    await coordinator.removeGame(OWNER, two.id);
    assert.equal((f.db.prepare("SELECT count(*) AS n FROM game_launches").get() as { n: number }).n, 1);
  } finally { await coordinator.close(); f.db.close(); }
});
test("a match without a winner: something else starts, a game is ended, or a deck is refused", async () => {
  let n = 0;
  const f = matchFixture(1, () => `match_start_request_${++n}`);
  const closed = async (id: string) => (await f.coordinator.match(OWNER, id)).closed;
  try {
    const ended = (await f.begin()).game!;
    await f.coordinator.endGame(OWNER, ended.id);
    const refused = (await f.begin()).game!;
    await f.over({ kind: "win", winner: 1 });
    const admit = f.adapter.admit;
    f.adapter.admit = async () => ({ state: "unsupported", format: "pioneer", code: "deck", seat: 1, deck_issues: ["private-list"] });
    const answer = await f.coordinator.matchGame(OWNER, refused.match!.id, { request_id: "refused_request_0001", after: refused.id, ...swap, first: true });
    assert.deepEqual(answer, { admission: { state: "unsupported", format: "pioneer", code: "deck", seat: 1 } });
    f.adapter.admit = admit;
    const left = (await f.begin()).game!;
    await f.over({ kind: "win", winner: 1 });
    await f.coordinator.launch(OWNER, pioneer, f.pair, key);
    await f.over({ kind: "draw" });
    // A rules error is for good, so its match is over; a refusal that comes after another tab started the game is not.
    const faulty = (await f.begin()).game!;
    f.setStatus({ rule_fault: true }); await f.coordinator.tick(); f.setStatus({ rule_fault: false });
    assert.equal(await closed(faulty.match!.id), "rule_fault");
    await f.coordinator.endGame(OWNER, faulty.id);
    const raced = (await f.begin()).game!, request = { after: raced.id, ...swap, first: true };
    await f.over({ kind: "win", winner: 1 });
    f.adapter.admit = async (...call) => {
      f.adapter.admit = admit;
      await f.coordinator.matchGame(OWNER, raced.match!.id, { ...request, deck: DECK, sideboard: BESIDE, request_id: "other_tab_request_01" });
      return { state: "unsupported", format: call[0], code: "deck", seat: 0 };
    };
    await assert.rejects(f.coordinator.matchGame(OWNER, raced.match!.id, { ...request, request_id: "slow_tab_request_001" }), { status: 409 });
    assert.equal(await closed(raced.match!.id), null);
    assert.deepEqual(await Promise.all([ended, refused, left].map(game => closed(game.match!.id))), ["owner_ended", "refused", "replaced"]);
    await assert.rejects(f.coordinator.matchGame(OWNER, left.match!.id, { request_id: "too_late_request_001", after: left.id, ...swap, first: true }), { status: 409 });
    // Ending a match first takes a deciding result the host already has.
    f.setStatus({ outcome: { kind: "win", winner: 1 } });
    await assert.rejects(f.coordinator.endMatch(OWNER, raced.match!.id), { status: 409 });
    f.setStatus({ outcome: null });
    const settled = await f.coordinator.match(OWNER, raced.match!.id);
    assert.deepEqual([settled.closed, settled.wins, settled.games[1]!.state], ["decided", [0, 2], "completed"]);
  } finally { await f.coordinator.close(); f.db.close(); }
});
test("nothing told of a second game says which cards were swapped", async () => {
  const told = await Promise.all([swap, { deck: DECK, sideboard: BESIDE }].map(async piles => {
    const f = matchFixture(1);
    try {
      const one = (await f.begin()).game!;
      await f.over({ kind: "win", winner: 1 });
      const { game } = await f.coordinator.matchGame(OWNER, one.match!.id, { request_id: "second_game_request_1", after: one.id, ...piles, first: true });
      const [view] = await f.coordinator.views(OWNER, [game!]);
      const host = f.ensured.at(-1)!, own = JSON.stringify(exportAccount(f.db, OWNER).tables.game_matches);
      assert.equal(JSON.stringify([f.ensured, game]).includes("sideboard"), false);
      assert.equal(JSON.parse(JSON.parse(own)[0].registered).length, 1);
      const plain = (value: unknown) => JSON.parse(JSON.stringify(value).replaceAll(/"[a-f0-9]{32}"/g, '"id"'));
      return plain({ view, opponent: host.decks![1], rest: { ...host, decks: null, deck_sha256: null } });
    } finally { await f.coordinator.close(); f.db.close(); }
  }));
  assert.deepEqual(told[0], told[1]);
});
