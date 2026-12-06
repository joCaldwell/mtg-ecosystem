import { afterEach, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { changePlaytest, getPlaytest, savePlaytestUi, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import { exportAccount } from "../src/accounts.ts";
import { playtestHistorySteps } from "../src/db.ts";
import { framedSession } from "../src/playtest/history.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

// One migrated in-memory database per file; each test rolls back via SAVEPOINT.
const sharedDb = testDb();
beforeEach(() => sharedDb.exec("SAVEPOINT playtest_case"));
afterEach(() => {
  sharedDb.exec("ROLLBACK TO playtest_case");
  sharedDb.exec("RELEASE playtest_case");
});

function table(extra: string[] = [], opponents = 0) {
  const db = sharedDb, deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring");
  for (const oracle of extra) add(db, deck, oracle);
  let view = startPlaytest(db, OWNER, deck, { mode: "practice" });
  const act = (action: PlaytestAction) => {
    view = changePlaytest(db, OWNER, deck, { session_id: view.session.id, expected_version: view.session.version, action });
    return view;
  };
  if (opponents) act({ type: "opponents", count: opponents });
  act({ type: "keep" });
  return { db, deck, act, get view(): PlaytestView { return view; } };
}

/** Rewrites the stored payload the way a bad merge left it. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function store(t: ReturnType<typeof table>, edit: (stored: any) => void) {
  const stored = JSON.parse(JSON.stringify(t.view.session));
  edit(stored);
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(JSON.stringify(stored), t.deck);
}
/** Rewrites the stored payload the way an older build left it, with whole
 * frames as its history, then upgrades it as opening the database does
 * (schema 21). Returns the older build's bytes. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function storeFramed(t: ReturnType<typeof table>, edit: (stored: any) => void): string {
  const stored = JSON.parse(JSON.stringify(framedSession(t.view.session)));
  edit(stored);
  const raw = JSON.stringify(stored);
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(raw, t.deck);
  playtestHistorySteps(t.db);
  return raw;
}
/** The saved table with its history as whole frames. */
const framed = (t: { db: ReturnType<typeof testDb>; deck: number }) => framedSession(getPlaytest(t.db, OWNER, t.deck)!.session);

test("a session saved before engine-shaped fields parses with defaults and canonical counters", () => {
  const t = table();
  const id = t.view.session.frame.zones.hand[0];
  t.act({ type: "draw", count: 1 });
  t.act({ type: "undo" }); // a populated future
  storeFramed(t, (stored) => {
    // The first format-1 sessions had no player state or engine-shaped fields,
    // and stored counters under whatever name was typed.
    for (const f of [stored.frame, ...stored.past, ...stored.future]) {
      delete f.player;
      for (const o of Object.values(f.objects) as Record<string, unknown>[])
        for (const key of ["owner", "controller", "face_down", "summoning_sick"]) delete o[key];
    }
    stored.frame.objects[id].counters = { "+1/+1": 2, "−1/−1": 1, Charge: 3, Doom: 1, constructor: 2 };
  });
  const read = framed(t);
  assert.deepEqual(read.frame.player, { counters: {}, monarch: false, initiative: false, top_revealed: false, commander_damage: {} });
  // Every frame gets the defaults.
  for (const f of [read.frame, ...read.past, ...read.future]) assert.deepEqual(f.player.counters, {});
  const obj = read.frame.objects[id];
  assert.deepEqual([obj.owner, obj.controller, obj.face_down, obj.summoning_sick], [0, 0, false, false]);
  assert.deepEqual({ ...obj.counters }, { p1p1: 2, m1m1: 1, charge: 3, Doom: 1, constructor: 2 });
  assert.ok(read.cards["id-atraxa"].image_normal !== undefined, "card images survive parsing");
  // The migrated session keeps working, and undo frames stay independent.
  t.act({ type: "player-counter", name: "energy", delta: 1 });
  t.act({ type: "undo" });
  t.act({ type: "redo" });
  assert.deepEqual(t.view.session.frame.player.counters, { energy: 1 });
  assert.deepEqual(framedSession(t.view.session).past.at(-1)!.player.counters, {});
});

test("merged counter names that would overflow keep the older table's exact bytes instead of converting it", () => {
  const t = table();
  t.act({ type: "draw", count: 1 });
  t.act({ type: "undo" });
  const raw = storeFramed(t, (stored) => {
    const f = stored.future[0], id = f.zones.hand[0];
    f.objects[id].counters = { Charge: 1000000, charge: 1 };
  });
  assert.equal(getPlaytest(t.db, OWNER, t.deck), null);
  assert.deepEqual(t.db.prepare("SELECT deck_id, user_id, payload_json FROM playtest_unreadable").all().map((r) => ({ ...r })),
    [{ deck_id: t.deck, user_id: OWNER.user_id, payload_json: raw }]);
});

test("prototype names are ordinary counters; __proto__ is refused", () => {
  const t = table();
  const [a] = t.view.session.frame.zones.hand;
  t.act({ type: "move", ids: [a], zone: "battlefield" });
  t.act({ type: "counter", id: a, name: "constructor", delta: 2 });
  t.act({ type: "counter", id: a, name: "toString", delta: 1 });
  t.act({ type: "counter", id: a, name: "constructor", delta: -1 });
  assert.deepEqual({ ...t.view.session.frame.objects[a].counters }, { constructor: 1, toString: 1 });
  assert.throws(() => t.act({ type: "counter", id: a, name: "__proto__", delta: 1 }), /counter name/);
  assert.deepEqual({ ...getPlaytest(t.db, OWNER, t.deck)!.session.frame.objects[a].counters }, { constructor: 1, toString: 1 });
});

test("proliferate follows CR 701.34a: each chosen permanent and player gets one of each kind it has", () => {
  const t = table();
  const [a, b] = t.view.session.frame.zones.hand;
  t.act({ type: "move", ids: [a, b], zone: "battlefield" });
  t.act({ type: "counter", id: a, name: "+1/+1", delta: 2 });
  t.act({ type: "counter", id: a, name: "-1/-1", delta: 1 });
  t.act({ type: "counter", ids: [a, b], name: "Charge", delta: 1 });
  t.act({ type: "player-counter", name: "energy", delta: 2 });
  t.act({ type: "player-counter", name: "poison", delta: 1 });
  t.act({ type: "proliferate", ids: [a], player: true });
  const f = t.view.session.frame;
  assert.deepEqual({ ...f.objects[a].counters }, { p1p1: 3, m1m1: 2, charge: 2 });
  assert.deepEqual({ ...f.objects[b].counters }, { charge: 1 }, "an unchosen permanent is unchanged");
  assert.deepEqual(f.player.counters, { energy: 3, poison: 2 }, "the chosen player gets every kind it has");
  t.act({ type: "proliferate", ids: [b], player: false });
  assert.deepEqual(t.view.session.frame.player.counters, { energy: 3, poison: 2 });
  assert.throws(() => t.act({ type: "proliferate", ids: [a, a], player: false }), /once/);
  t.act({ type: "designation", name: "monarch", value: true });
  assert.equal(t.view.session.frame.player.monarch, true);
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.player.monarch, false);
});

test("counters stop at zero, and a mixed batch is one undo step", () => {
  const t = table();
  const [a, b] = t.view.session.frame.zones.hand;
  t.act({ type: "move", ids: [a, b], zone: "battlefield" });
  t.act({ type: "counter", id: a, name: "+1/+1", delta: 2 });
  t.act({ type: "counter", id: a, name: "+1/+1", delta: -5 });
  assert.deepEqual({ ...t.view.session.frame.objects[a].counters }, {});
  t.act({ type: "player-counter", name: "poison", delta: -1 });
  assert.deepEqual(t.view.session.frame.player.counters, {});
  // A hotkey over a mixed selection: each target gets its own kind.
  const steps = t.view.session.past.length;
  t.act({ type: "batch", actions: [
    { type: "counter", ids: [a], name: "loyalty", delta: 1 },
    { type: "counter", ids: [b], name: "p1p1", delta: 1 },
    { type: "token", copy_id: a },
    { type: "token", copy_id: b },
  ] });
  const f = t.view.session.frame;
  assert.deepEqual([{ ...f.objects[a].counters }, { ...f.objects[b].counters }], [{ loyalty: 1 }, { p1p1: 1 }]);
  assert.equal(f.zones.battlefield.length, 4);
  assert.equal(t.view.session.past.length, steps + 1);
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.zones.battlefield.length, 2);
  assert.deepEqual({ ...t.view.session.frame.objects[a].counters }, {});
  assert.equal(t.view.session.future.length, 1);
});

test("commander tax counts casts, not resolution or putting onto the battlefield", () => {
  const t = table();
  const commander = t.view.session.frame.zones.command[0];
  const casts = () => t.view.session.frame.objects[commander].cast_count;
  t.act({ type: "move", ids: [commander], zone: "stack", intent: "cast" });
  assert.equal(casts(), 1);
  t.act({ type: "move", ids: [commander], zone: "battlefield", intent: "resolve" });
  assert.equal(casts(), 1);
  t.act({ type: "move", ids: [commander], zone: "command" });
  t.act({ type: "move", ids: [commander], zone: "battlefield" }); // put
  assert.equal(casts(), 1);
  t.act({ type: "move", ids: [commander], zone: "command" });
  t.act({ type: "move", ids: [commander], zone: "battlefield", intent: "cast" }); // cast without the stack
  assert.equal(casts(), 2);
  t.act({ type: "undo" });
  assert.equal(casts(), 1);
  t.act({ type: "redo" });
  assert.equal(casts(), 2);
});

test("an unreadable session asks for a new test instead of being misread", () => {
  const t = table();
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(JSON.stringify({ format: 1, frame: {} }), t.deck);
  assert.throws(() => getPlaytest(t.db, OWNER, t.deck), /start a new session/);
});

test("replacing an unreadable session keeps its exact bytes, owned with the account", () => {
  const t = table();
  const raw = JSON.stringify({ format: 1, frame: {}, note: "unreadable" });
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(raw, t.deck);
  // Retry reads it again and changes nothing.
  assert.throws(() => getPlaytest(t.db, OWNER, t.deck), /start a new session/);
  const kept = () => t.db.prepare("SELECT deck_id, user_id, payload_json FROM playtest_unreadable").all().map((r) => ({ ...r }));
  assert.deepEqual(kept(), []);
  const fresh = startPlaytest(t.db, OWNER, t.deck, { mode: "commander", replace: true });
  assert.equal(fresh.session.past.length, 0);
  assert.deepEqual(kept(), [{ deck_id: t.deck, user_id: OWNER.user_id, payload_json: raw }]);
  // A readable session replaced later is not copied there.
  startPlaytest(t.db, OWNER, t.deck, { mode: "commander", replace: true, session_id: fresh.session.id, expected_version: fresh.session.version });
  assert.equal(kept().length, 1);
  assert.deepEqual(exportAccount(t.db, OWNER).tables.playtest_unreadable?.map((r) => r.payload_json), [raw]);
});

const ids = (t: ReturnType<typeof table>) => t.view.session.frame.zones;
/** The log of the current timeline after keeping, as the table shows it. */
const shown = (t: ReturnType<typeof table>) => {
  const s = t.view.session;
  return s.log.filter((e) => e.step <= s.frame.step && e.kind !== "keep");
};

test("a session saved before the log, day/night and top-revealed parses, undoes and redoes", () => {
  const t = table();
  t.act({ type: "draw", count: 1 });
  t.act({ type: "draw", count: 1 });
  t.act({ type: "undo" }); // a populated past and future
  storeFramed(t, (stored) => {
    delete stored.log;
    for (const f of [stored.frame, ...stored.past, ...stored.future]) {
      delete f.step;
      delete f.day_night;
      delete f.player.top_revealed;
    }
  });
  const read = framed(t);
  const frames = [read.frame, ...read.past, ...read.future];
  assert.ok(read.past.length > 0 && read.future.length === 1);
  assert.deepEqual(read.log, []);
  for (const f of frames) assert.deepEqual([f.step, f.day_night, f.player.top_revealed], [0, "neither", false]);
  // Redo and undo still swap the stored frames, and the log starts with the next action.
  const hand = read.frame.zones.hand.length;
  t.act({ type: "redo" });
  assert.equal(ids(t).hand.length, hand + 1);
  t.act({ type: "undo" });
  t.act({ type: "mill", count: 2 });
  assert.equal(t.view.session.frame.step, 1);
  assert.deepEqual(shown(t).map((e) => [e.kind, e.count]), [["mill", 2]]);
  t.act({ type: "undo" });
  assert.deepEqual(shown(t), []);
  assert.equal(t.view.session.log.length, 1, "the undone entry waits for redo");
  t.act({ type: "redo" });
  assert.equal(shown(t).length, 1);
});

test("a session with a log, past and future round-trips unchanged", () => {
  const t = table();
  const [land] = ids(t).hand.filter((id) => t.view.session.frame.objects[id].oracle_id === "id-forest");
  t.act({ type: "move", ids: [land], zone: "battlefield" });
  t.act({ type: "day-night", value: "day" });
  t.act({ type: "top-revealed", value: true });
  t.act({ type: "face-down", ids: [land], face_down: true });
  t.act({ type: "undo" });
  const before = JSON.parse(JSON.stringify(t.view.session));
  assert.ok(before.past.length > 0 && before.future.length > 0 && before.log.length > 0);
  assert.deepEqual(JSON.parse(JSON.stringify(getPlaytest(t.db, OWNER, t.deck)!.session)), before);
  t.act({ type: "redo" });
  assert.equal(t.view.session.frame.objects[land].face_down, true);
});

test("library tools: draw from the bottom, mill, reveal and the revealed top card", () => {
  const t = table();
  const lib = [...ids(t).library];
  t.act({ type: "draw", count: 2, bottom: true });
  assert.deepEqual(ids(t).hand.slice(-2), [lib.at(-1), lib.at(-2)]);
  assert.deepEqual(ids(t).library, lib.slice(0, -2));
  t.act({ type: "mill", count: 3 });
  assert.deepEqual(ids(t).graveyard, lib.slice(0, 3));
  t.act({ type: "reveal" });
  assert.deepEqual(ids(t).library, lib.slice(3, -2), "revealing does not move the card");
  t.act({ type: "top-revealed", value: true });
  assert.equal(t.view.session.frame.player.top_revealed, true);
  const cards = (id: string) => t.view.session.frame.objects[id].oracle_id;
  assert.deepEqual(shown(t).map((e) => [e.kind, e.count ?? null, e.private ?? false]), [
    ["draw", 2, true], ["mill", 3, false], ["reveal", 1, false], ["top-revealed", null, false],
  ]);
  assert.deepEqual(shown(t)[2].cards, [cards(lib[3])]);
  assert.equal(shown(t)[0].position, "bottom");
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.player.top_revealed, false);
});

test("looking at the top cards places each one in a single undo step", () => {
  const t = table();
  const lib = [...ids(t).library];
  const [a, b, c, d, e] = lib;
  const steps = t.view.session.past.length;
  t.act({ type: "arrange-top", looked: [a, b, c, d, e], top: [c, a], bottom: [d], hand: [b], graveyard: [e], exile: [] });
  const f = t.view.session.frame;
  assert.deepEqual(f.zones.library, [c, a, ...lib.slice(5), d]);
  assert.ok(f.zones.hand.at(-1) === b && f.zones.graveyard.at(-1) === e);
  assert.equal(t.view.session.past.length, steps + 1);
  assert.deepEqual(shown(t).map((x) => [x.kind, x.to ?? null, x.count, x.private ?? false]), [
    ["look", null, 5, false], ["move", "library", 1, true], ["move", "hand", 1, true], ["move", "graveyard", 1, false],
  ]);
  t.act({ type: "undo" });
  assert.deepEqual(ids(t).library, lib);
  // Every looked-at card once, and only the actual top cards.
  assert.throws(() => t.act({ type: "arrange-top", looked: [a, b], top: [a, a], bottom: [], hand: [], graveyard: [], exile: [] }), /once/);
  assert.throws(() => t.act({ type: "arrange-top", looked: [b], top: [b], bottom: [], hand: [], graveyard: [], exile: [] }), /look again/);
  // The same cards in another order are a changed library too.
  assert.throws(() => t.act({ type: "arrange-top", looked: [b, a], top: [b, a], bottom: [], hand: [], graveyard: [], exile: [] }), /look again/);
  t.act({ type: "move", ids: [b], zone: "library", index: 0 }); // b, a, c, ...
  assert.throws(() => t.act({ type: "arrange-top", looked: [a, b], top: [a, b], bottom: [], hand: [], graveyard: [], exile: [] }), /look again/);
});

test("face-down permanents: battlefield only, a 2/2 in the creature row, revealed as they leave", () => {
  const t = table();
  const [a, b] = ids(t).hand;
  assert.throws(() => t.act({ type: "face-down", ids: [a], face_down: true }), /battlefield/);
  t.act({ type: "move", ids: [a, b], zone: "battlefield" });
  t.act({ type: "face-down", ids: [a, b], face_down: true });
  const f = t.view.session.frame;
  assert.deepEqual([f.objects[a].face_down, f.objects[b].face_down], [true, true]);
  assert.deepEqual([f.objects[a].row, f.objects[b].row], ["creatures", "creatures"]);
  t.act({ type: "counter", id: a, name: "+1/+1", delta: 1 });
  t.act({ type: "face-down", ids: [b], face_down: false });
  t.act({ type: "move", ids: [a], zone: "graveyard" });
  assert.equal(t.view.session.frame.objects[a].face_down, false);
  const log = shown(t).slice(-4);
  // Turning a permanent face down and what happens to it while face down
  // are private, with the public labels the table shows (CR 708.5–6); it is
  // revealed as it turns up or leaves (CR 708.9).
  assert.deepEqual(log.map((e) => [e.kind, e.private ?? false, e.labels]), [
    ["face-down", true, ["Face-down 1", "Face-down 2"]], ["counter", true, ["Face-down 1"]], ["face-up", false, undefined], ["move", false, undefined],
  ]);
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.objects[a].face_down, true);
});

test("the log names lands played and spells cast, turn by turn, and undo keeps it consistent", () => {
  const db = sharedDb, deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring", { quantity: 20 });
  let view = startPlaytest(db, OWNER, deck, { mode: "commander" });
  const act = (action: PlaytestAction) => {
    view = changePlaytest(db, OWNER, deck, { session_id: view.session.id, expected_version: view.session.version, action });
  };
  const log = () => view.session.log.filter((e) => e.step <= view.session.frame.step);
  act({ type: "mulligan" });
  act({ type: "keep" });
  const objects = () => view.session.frame.objects;
  // Arrange a known hand: one Forest and one Sol Ring on top of the library.
  const lib = view.session.frame.zones.library;
  const forest = lib.find((id) => objects()[id].oracle_id === "id-forest")!;
  const ring = lib.find((id) => objects()[id].oracle_id === "id-solring")!;
  act({ type: "move", ids: [ring], zone: "library", index: 0 });
  act({ type: "move", ids: [forest], zone: "library", index: 0 });
  act({ type: "draw", count: 2 });
  act({ type: "move", ids: [forest], zone: "battlefield", intent: "land" });
  act({ type: "move", ids: [ring], zone: "battlefield", intent: "cast" });
  act({ type: "next-turn" });
  const commander = view.session.frame.zones.command[0];
  act({ type: "move", ids: [commander], zone: "stack", intent: "cast" });
  act({ type: "life", value: 37 });
  assert.deepEqual(log().map((e) => [e.turn, e.kind]), [
    [0, "mulligan"], [0, "keep"], [1, "move"], [1, "move"], [1, "draw"], [1, "land"], [1, "cast"], [2, "cast"], [2, "life"],
  ]);
  assert.deepEqual(log().find((e) => e.kind === "life"), { ...log().at(-1), value: 37, delta: -3 });
  assert.equal(log().find((e) => e.kind === "mulligan")!.value, 1);
  assert.equal(log().find((e) => e.kind === "keep")!.value, 7, "the first multiplayer mulligan is free");
  // Undo two steps, act, and the undone entries are gone for good.
  act({ type: "undo" });
  act({ type: "undo" });
  assert.deepEqual(log().at(-1)!.kind, "cast");
  assert.equal(log().at(-1)!.turn, 1);
  act({ type: "mill", count: 1 });
  assert.deepEqual(view.session.log.slice(-2).map((e) => [e.turn, e.kind]), [[1, "cast"], [2, "mill"]]);
  assert.deepEqual(view.session.future, []);
});

test("day/night is a designation with undo and redo", () => {
  const t = table();
  assert.equal(t.view.session.frame.day_night, "neither");
  t.act({ type: "day-night", value: "day" });
  t.act({ type: "day-night", value: "night" });
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.day_night, "day");
  t.act({ type: "redo" });
  assert.equal(t.view.session.frame.day_night, "night");
  assert.deepEqual(shown(t).map((e) => e.state), ["day", "night"]);
});

const reload = (t: ReturnType<typeof table>) => framed(t);
const oracle = (t: ReturnType<typeof table>, id: string) => t.view.session.frame.objects[id].oracle_id;
const find = (t: ReturnType<typeof table>, zone: keyof PlaytestView["session"]["frame"]["zones"], card: string) => {
  const id = ids(t)[zone].find((x) => oracle(t, x) === card);
  if (id) return id;
  // Fetch it from the library onto the hand first.
  const lib = ids(t).library.find((x) => oracle(t, x) === card)!;
  t.act({ type: "move", ids: [lib], zone });
  return lib;
};

test("a life total that swings across the whole range saves, reloads and undoes", () => {
  const t = table();
  t.act({ type: "life", value: 1000000 });
  t.act({ type: "life", value: -1000000 });
  assert.equal(shown(t).at(-1)!.delta, -2000000);
  const read = reload(t);
  assert.equal(read.frame.life, -1000000);
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.life, 1000000);
  assert.equal(reload(t).frame.life, 1000000);
});

test("casting, resolving, playing a land and putting are distinct moves", () => {
  const t = table(["id-counterspell", "id-rampant"]);
  const spell = find(t, "hand", "id-counterspell"), ring = find(t, "hand", "id-solring");
  const land = find(t, "hand", "id-forest"), sorcery = find(t, "hand", "id-rampant");
  const stats = () => { const { drawn, lands, spells } = t.view.session.frame.stats; return { drawn, lands, spells }; };
  const before = stats();
  // An instant or sorcery is cast onto the stack, never onto the battlefield.
  assert.throws(() => t.act({ type: "move", ids: [spell], zone: "battlefield", intent: "cast" }), /stack/);
  assert.throws(() => t.act({ type: "move", ids: [ring], zone: "battlefield", intent: "land" }), /land/);
  t.act({ type: "move", ids: [spell], zone: "stack", intent: "cast" });
  t.act({ type: "move", ids: [spell], zone: "graveyard", intent: "resolve" }); // CR 608.2n
  t.act({ type: "move", ids: [ring], zone: "battlefield", intent: "cast" });
  t.act({ type: "move", ids: [land], zone: "battlefield", intent: "land" });
  // Put onto the battlefield on purpose, and cast again from exile.
  t.act({ type: "move", ids: [sorcery], zone: "battlefield" });
  t.act({ type: "move", ids: [sorcery], zone: "exile" });
  t.act({ type: "move", ids: [sorcery], zone: "stack", intent: "cast" });
  assert.deepEqual(shown(t).slice(-7).map((e) => [e.kind, e.from, e.to]), [
    ["cast", "hand", "stack"], ["resolve", "stack", "graveyard"], ["cast", "hand", "battlefield"],
    ["land", "hand", "battlefield"], ["move", "hand", "battlefield"], ["move", "battlefield", "exile"], ["cast", "exile", "stack"],
  ]);
  assert.deepEqual(stats(), { ...before, lands: before.lands + 1, spells: before.spells + 3 });
  assert.equal(ids(t).graveyard.at(-1), spell);
  // A double-click over mixed cards is one batch of moves: one undo step.
  t.act({ type: "undo" });
  t.act({ type: "undo" });
  t.act({ type: "undo" });
  t.act({ type: "undo" });
  t.act({ type: "undo" });
  const step = t.view.session.frame.step;
  t.act({ type: "batch", actions: [
    { type: "move", ids: [land], zone: "battlefield", intent: "land" },
    { type: "move", ids: [sorcery], zone: "stack", intent: "cast" },
  ] });
  assert.equal(t.view.session.frame.step, step + 1);
  assert.deepEqual(stats(), { ...before, lands: before.lands + 1, spells: before.spells + 2 });
  assert.throws(() => t.act({ type: "batch", actions: [{ type: "move", ids: [ring], zone: "graveyard", face_down: true }] }), /face down/);
  t.act({ type: "undo" });
  assert.deepEqual(stats(), { ...before, spells: before.spells + 1 });
});

test("a one-off reveal belongs to that card and the next action retires it", () => {
  const t = table();
  const [a, b] = ids(t).library;
  t.act({ type: "reveal" });
  assert.equal(t.view.session.frame.revealed, a);
  t.act({ type: "undo" });
  t.act({ type: "mill", count: 1 });
  assert.equal(t.view.session.frame.revealed, null, "the next card is not shown in its place");
  assert.equal(ids(t).library[0], b);
  // A revealed card drawn is public; the card under it is not.
  t.act({ type: "reveal" });
  t.act({ type: "draw", count: 2 });
  assert.equal(t.view.session.frame.revealed, null);
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.kind, e.cards, e.private ?? false]), [
    ["draw", [oracle(t, b)], false], ["draw", [oracle(t, ids(t).hand.at(-1)!)], true],
  ]);
  // With the top revealed, every card drawn from the top was seen.
  t.act({ type: "top-revealed", value: true });
  t.act({ type: "draw", count: 2 });
  assert.deepEqual(shown(t).slice(-1).map((e) => [e.count, e.private ?? false]), [[2, false]]);
  t.act({ type: "draw", count: 1, bottom: true });
  assert.deepEqual(shown(t).slice(-1).map((e) => [e.position, e.private ?? false]), [["bottom", true]]);
  // Revealing, then drawing the last card, leaves nothing revealed; an
  // empty library has nothing to reveal.
  t.act({ type: "reveal" });
  t.act({ type: "draw", count: 1000 });
  assert.equal(t.view.session.frame.revealed, null);
  assert.throws(() => t.act({ type: "reveal" }), /empty/);
});

test("a token copy of a face-down permanent is a nameless face-up 2/2", () => {
  const t = table();
  const land = find(t, "hand", "id-forest");
  t.act({ type: "move", ids: [land], zone: "battlefield", intent: "land" });
  t.act({ type: "face-down", ids: [land], face_down: true });
  t.act({ type: "token", copy_id: land });
  const token = ids(t).battlefield.at(-1)!;
  const copy = () => t.view.session.frame.objects[token];
  const card = t.view.session.cards[copy().oracle_id];
  assert.deepEqual([card.name, card.type_line, card.power, card.toughness, card.faces.length], ["", "Creature", "2", "2", 0]);
  assert.deepEqual([copy().face_down, copy().row], [false, "creatures"]);
  assert.deepEqual(shown(t).at(-1)!.cards, [copy().oracle_id], "the log does not name the original");
  // The original turning up leaves the copy nameless; moved off the
  // battlefield, the copy ceases to exist (CR 111.7).
  t.act({ type: "face-down", ids: [land], face_down: false });
  assert.equal(copy().oracle_id, card.oracle_id);
  t.act({ type: "move", ids: [token], zone: "graveyard" });
  assert.equal(copy(), undefined);
  assert.equal(reload(t).cards[card.oracle_id].name, "", "the session keeps the copy's card");
});

test("game totals live in the frames: undo, redo, log trimming and older sessions", () => {
  const t = table();
  t.act({ type: "draw", count: 2 });
  t.act({ type: "move", ids: [find(t, "hand", "id-forest")], zone: "battlefield", intent: "land" });
  assert.deepEqual(t.view.session.frame.stats, { drawn: 2, lands: 1, spells: 0, since_turn: null });
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.stats.lands, 0);
  t.act({ type: "redo" });
  assert.equal(t.view.session.frame.stats.lands, 1);
  // Over ten thousand entries trims the oldest without changing the totals.
  store(t, (stored) => {
    const step = stored.frame.step;
    while (stored.log.length < 10000) stored.log.push({ step, turn: 1, seat: 0, kind: "shuffle" });
  });
  for (const life of [39, 38, 37]) t.act({ type: "life", value: life });
  assert.equal(t.view.session.log.length, 10000);
  assert.ok(!t.view.session.log.some((e) => e.kind === "draw"));
  assert.deepEqual(t.view.session.frame.stats, { drawn: 2, lands: 1, spells: 0, since_turn: null });
  // A session saved before the totals counts from the turn it was read.
  t.act({ type: "next-turn" });
  t.act({ type: "next-turn" });
  storeFramed(t, (stored) => { for (const f of [stored.frame, ...stored.past]) delete f.stats; });
  const read = reload(t);
  assert.deepEqual(read.frame.stats, { drawn: 0, lands: 0, spells: 0, since_turn: 3 });
  assert.equal(read.past.at(-1)!.stats.since_turn, 2);
});

test("log entries state what actually happened", () => {
  const t = table();
  const [a, b, c] = ids(t).hand;
  // Asked for 99th, a card lands under the last library card.
  const library = ids(t).library.length;
  t.act({ type: "move", ids: [a], zone: "library", index: 98 });
  assert.equal(shown(t).at(-1)!.position, library + 1);
  assert.equal(ids(t).library.at(-1), a);
  // Counters stop at zero, so the logged change is the change made.
  t.act({ type: "move", ids: [b, c], zone: "battlefield" });
  t.act({ type: "counter", id: b, name: "charge", delta: 1 });
  t.act({ type: "counter", id: c, name: "charge", delta: 5 });
  t.act({ type: "counter", ids: [b, c], name: "charge", delta: -3 });
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.delta, e.cards]), [[-1, [oracle(t, b)]], [-3, [oracle(t, c)]]]);
  // A proliferate that only reaches the player says so.
  t.act({ type: "player-counter", name: "poison", delta: 1 });
  t.act({ type: "proliferate", ids: [b], player: true });
  assert.deepEqual(shown(t).at(-1), { ...shown(t).at(-1)!, kind: "proliferate", count: 0, on: true });
  assert.equal(shown(t).at(-1)!.cards, undefined);
  // A selection mixing face-up and face-down permanents logs each card by
  // what other players can see.
  t.act({ type: "face-down", ids: [c], face_down: true });
  t.act({ type: "counter", ids: [b, c], name: "+1/+1", delta: 1 });
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.cards, e.private ?? false, e.labels]), [[[oracle(t, b)], false, undefined], [undefined, true, ["Face-down 1"]]]);
});

test("the service enforces what each intent means, whatever the client sends", () => {
  const t = table(["id-counterspell"]);
  const spell = find(t, "hand", "id-counterspell"), ring = find(t, "hand", "id-solring");
  const land = find(t, "hand", "id-forest");
  const spells = () => t.view.session.frame.stats.spells;
  const before = spells();
  // A land is played, never cast: not onto the stack either (CR 305.1, 305.9).
  assert.throws(() => t.act({ type: "move", ids: [land], zone: "stack", intent: "cast" }), /land is played/);
  assert.throws(() => t.act({ type: "move", ids: [land], zone: "battlefield", intent: "cast", face_down: true }), /land is played/);
  t.act({ type: "move", ids: [land], zone: "stack" });
  assert.equal(spells(), before, "putting a land on the stack is not a spell");
  // An instant resolves only into the graveyard (CR 608.2n); a permanent
  // spell only onto the battlefield (CR 608.3).
  t.act({ type: "move", ids: [spell, ring], zone: "stack", intent: "cast" });
  assert.throws(() => t.act({ type: "move", ids: [spell], zone: "battlefield", intent: "resolve" }), /graveyard/);
  assert.throws(() => t.act({ type: "move", ids: [ring], zone: "graveyard", intent: "resolve" }), /battlefield/);
  assert.equal(ids(t).stack.includes(spell), true);
  t.act({ type: "move", ids: [spell], zone: "graveyard", intent: "resolve" });
  t.act({ type: "move", ids: [ring], zone: "battlefield", intent: "resolve" });
  assert.equal(spells(), before + 2);
});

test("a face-down permanent saved in another lane reloads in the creature row", () => {
  const t = table();
  const land = find(t, "hand", "id-forest");
  t.act({ type: "move", ids: [land], zone: "battlefield", intent: "land" });
  t.act({ type: "face-down", ids: [land], face_down: true });
  // An older build left it in the land lane.
  store(t, (stored) => { stored.frame.objects[land].row = "lands"; });
  assert.equal(reload(t).frame.objects[land].row, "creatures");
  // Moving it to another lane keeps it with the creatures while face down.
  t.act({ type: "move", ids: [land], zone: "battlefield", row: "lands" });
  assert.equal(t.view.session.frame.objects[land].row, "creatures");
  t.act({ type: "face-down", ids: [land], face_down: false });
  assert.equal(t.view.session.frame.objects[land].row, "lands");
});

test("a token copy enters untapped with no counters (CR 707.2)", () => {
  const t = table();
  const ring = find(t, "hand", "id-solring");
  t.act({ type: "move", ids: [ring], zone: "battlefield" });
  t.act({ type: "tap", ids: [ring], tapped: true });
  t.act({ type: "counter", id: ring, name: "p1p1", delta: 3 });
  t.act({ type: "token", copy_id: ring });
  const copy = t.view.session.frame.objects[ids(t).battlefield.at(-1)!];
  assert.deepEqual([copy.oracle_id, copy.token, copy.tapped, { ...copy.counters }], [oracle(t, ring), true, false, {}]);
  const original = t.view.session.frame.objects[ring];
  assert.deepEqual([original.tapped, { ...original.counters }], [true, { p1p1: 3 }]);
});

test("cards inserted into the library together each log their own position", () => {
  const t = table();
  const [a, b] = ids(t).hand;
  t.act({ type: "move", ids: [b], zone: "graveyard" });
  t.act({ type: "move", ids: [a, b], zone: "library", index: 0 });
  assert.deepEqual(ids(t).library.slice(0, 2), [a, b]);
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.from, e.cards, e.position]), [
    ["hand", [oracle(t, a)], 1], ["graveyard", [oracle(t, b)], 2],
  ]);
  // Two cards from the same zone at index 1 each state their own position.
  t.act({ type: "move", ids: [a, b], zone: "graveyard" });
  t.act({ type: "move", ids: [a, b], zone: "library", index: 1 });
  assert.deepEqual(ids(t).library.slice(1, 3), [a, b]);
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.from, e.cards, e.position]), [
    ["graveyard", [oracle(t, a)], 2], ["graveyard", [oracle(t, b)], 3],
  ]);
});

test("a card drawn from the bottom is public when it was known as it was drawn", () => {
  const t = table();
  t.act({ type: "mill", count: ids(t).library.length - 2 });
  const [x, y] = ids(t).library;
  // Played revealed, the bottom card is hidden; the last one left is the top.
  t.act({ type: "top-revealed", value: true });
  t.act({ type: "draw", count: 2, bottom: true });
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.cards, e.private ?? false]), [
    [[oracle(t, x)], false], [[oracle(t, y)], true],
  ]);
  // A one-off reveal of the only card left: drawn from the bottom, it is public.
  t.act({ type: "undo" });
  t.act({ type: "top-revealed", value: false });
  t.act({ type: "draw", count: 1 });
  t.act({ type: "reveal" });
  t.act({ type: "draw", count: 1, bottom: true });
  assert.deepEqual(shown(t).at(-1)!.private ?? false, false);
  assert.deepEqual(shown(t).at(-1)!.cards, [oracle(t, y)]);
});

// Dummy opponents (docs/play-table.md; CR 2026-09-25).
/** Puts cards from the library straight onto the battlefield. */
const field = (t: ReturnType<typeof table>, ...cards: string[]) => cards.map((card) => {
  const id = [...ids(t).hand, ...ids(t).library].find((x) => oracle(t, x) === card)!;
  t.act({ type: "move", ids: [id], zone: "battlefield" });
  return id;
});
const commander = (t: ReturnType<typeof table>) => {
  const id = ids(t).command[0];
  t.act({ type: "move", ids: [id], zone: "battlefield" });
  return id;
};
const seat = (t: ReturnType<typeof table>, n: number) => t.view.session.frame.opponents[n - 1];

test("a new player goldfishes alone; a new game keeps the opponents last chosen; older sessions have none", () => {
  const t = table();
  assert.deepEqual(t.view.session.frame.opponents, []);
  assert.ok(!shown(t).some((e) => e.kind === "opponents"));
  // Seats join at 40 life, also during the opening hand.
  const fresh = startPlaytest(t.db, OWNER, t.deck, { mode: "commander", replace: true, session_id: t.view.session.id, expected_version: t.view.session.version });
  assert.deepEqual(fresh.session.frame.opponents, []);
  let view = changePlaytest(t.db, OWNER, t.deck, { session_id: fresh.session.id, expected_version: fresh.session.version, action: { type: "opponents", count: 3 } });
  assert.deepEqual(view.session.frame.opponents.map((o) => [o.name, o.life, o.defeated_turn]),
    [["Opponent 1", 40, null], ["Opponent 2", 40, null], ["Opponent 3", 40, null]]);
  view = changePlaytest(t.db, OWNER, t.deck, { session_id: view.session.id, expected_version: view.session.version, action: { type: "keep" } });
  // The next game, on this deck or another, keeps three.
  const again = startPlaytest(t.db, OWNER, t.deck, { mode: "commander", replace: true, session_id: view.session.id, expected_version: view.session.version });
  assert.equal(again.session.frame.opponents.length, 3);
  const other = newDeck(t.db);
  add(t.db, other, "id-forest", { quantity: 20 });
  assert.equal(startPlaytest(t.db, OWNER, other, { mode: "practice" }).session.frame.opponents.length, 3);
  assert.throws(() => changePlaytest(t.db, OWNER, t.deck, { session_id: again.session.id, expected_version: again.session.version, action: { type: "opponents", count: 6 } }));
});

test("a session saved before dummy opponents has none, in every frame", () => {
  const t = table([], 3);
  t.act({ type: "draw", count: 1 });
  t.act({ type: "undo" });
  storeFramed(t, (stored) => {
    for (const f of [stored.frame, ...stored.past, ...stored.future]) {
      delete f.opponents;
      for (const o of Object.values(f.objects) as Record<string, unknown>[]) { delete o.attacking; delete o.control; }
    }
  });
  const read = reload(t);
  assert.deepEqual(read.frame.opponents, []);
  assert.deepEqual([Object.values(read.frame.objects)[0].attacking, Object.values(read.frame.objects)[0].control], [null, []]);
  for (const f of [read.frame, ...read.past, ...read.future]) assert.deepEqual(f.opponents, []);
});

test("an attack mark is the player's: any permanent on the battlefield, at a player in the game other than its controller", () => {
  const t = table(["id-ball", "id-squadron-hawk"], 3);
  const [ball, hawk, ring] = field(t, "id-ball", "id-squadron-hawk", "id-solring");
  assert.throws(() => t.act({ type: "attack", ids: [ball], defender: 4 }), /not at this table/);
  assert.throws(() => t.act({ type: "attack", ids: [ids(t).library[0]], defender: 1 }), /on the battlefield/);
  // The table judges no eligibility: a tapped creature and an artifact are
  // marked as the player says, and marking taps them.
  t.act({ type: "tap", ids: [hawk], tapped: true });
  t.act({ type: "attack", ids: [ball, hawk, ring], defender: 2 });
  const f = t.view.session.frame;
  assert.deepEqual([ball, hawk, ring].map((id) => [f.objects[id].attacking, f.objects[id].tapped]), [[2, true], [2, true], [2, true]]);
  assert.deepEqual(shown(t).at(-1), { ...shown(t).at(-1), kind: "attack", target: 2, count: 3 });
  // An attacker may switch defenders, or leave combat.
  t.act({ type: "attack", ids: [ring], defender: 3 });
  t.act({ type: "attack", ids: [ring], defender: null });
  assert.equal(t.view.session.frame.objects[ring].attacking, null);
  assert.deepEqual([shown(t).at(-1)!.kind, shown(t).at(-1)!.on], ["attack", false]);
  // Giving an attacker away clears its mark; it never attacks its new controller.
  t.act({ type: "control", ids: [hawk], seat: 1 });
  assert.equal(t.view.session.frame.objects[hawk].attacking, null);
  assert.throws(() => t.act({ type: "attack", ids: [hawk], defender: 1 }), /its own controller/);
  assert.throws(() => t.act({ type: "attack", ids: [ball], defender: 0 }), /its own controller/);
  // The next turn ends combat.
  t.act({ type: "next-turn" });
  assert.equal(t.view.session.frame.objects[ball].attacking, null);
});

test("combat damage subtracts each marked attacker's current power and counts commander damage, and nothing else", () => {
  const t = table(["id-ball", "id-squadron-hawk", "id-goyf"], 3);
  const atraxa = commander(t);
  const [ball, hawk] = field(t, "id-ball", "id-squadron-hawk");
  assert.throws(() => t.act({ type: "combat-damage" }), /No creature is attacking/);
  t.act({ type: "counter", id: atraxa, name: "+1/+1", delta: 1 });
  t.act({ type: "counter", id: hawk, name: "-1/-1", delta: 3 });
  t.act({ type: "designation", name: "monarch", value: true, seat: 2 });
  t.act({ type: "attack", ids: [atraxa, ball], defender: 2 });
  t.act({ type: "attack", ids: [hawk], defender: 1 });
  t.act({ type: "combat-damage" });
  const f = t.view.session.frame;
  assert.deepEqual([seat(t, 2).life, seat(t, 2).commander_damage, seat(t, 1).life], [29, { [atraxa]: 5 }, 40]);
  assert.deepEqual([f.player.monarch, seat(t, 2).monarch], [false, true], "designations move only by hand");
  assert.ok([atraxa, ball, hawk].every((id) => f.objects[id].attacking === null));
  const [one, two] = shown(t).slice(-2);
  assert.deepEqual([one.target, one.value, one.cards], [1, 0, undefined], "power below 1 deals none (CR 510.1a)");
  assert.deepEqual([two.target, two.value, two.cards, two.amounts], [2, 11, ["id-atraxa"], [5]]);
  // A set power replaces the printed one; a non-number has to be set first.
  t.act({ type: "next-turn" });
  const goyf = field(t, "id-goyf")[0];
  t.act({ type: "attack", ids: [goyf], defender: 3 });
  assert.throws(() => t.act({ type: "combat-damage" }), /Tarmogoyf's power/);
  t.act({ type: "edit", id: goyf, power: "3", toughness: "4" });
  t.act({ type: "combat-damage" });
  assert.equal(seat(t, 3).life, 37);
  // Commander damage can also be corrected by hand, never below zero.
  t.act({ type: "commander-damage", seat: 2, id: atraxa, delta: -10 });
  assert.deepEqual(seat(t, 2).commander_damage, {});
  assert.throws(() => t.act({ type: "commander-damage", seat: 2, id: ball, delta: 1 }), /from a commander/);
});

test("a dummy's creatures attack you or another dummy; combat damage resolves every attacker at once (CR 510.2)", () => {
  const t = table(["id-ball", "id-squadron-hawk"], 3);
  const [ball, hawk] = field(t, "id-ball", "id-squadron-hawk");
  t.act({ type: "token", oracle_id: "id-llanowar", for: 2 });
  const elf = ids(t).battlefield.at(-1)!;
  t.act({ type: "control", ids: [hawk], seat: 1 });
  t.act({ type: "designation", name: "monarch", value: true });
  t.act({ type: "designation", name: "initiative", value: true, seat: 3 });
  t.act({ type: "attack", ids: [hawk], defender: 0 });
  t.act({ type: "attack", ids: [elf], defender: 0 });
  t.act({ type: "attack", ids: [ball], defender: 3 });
  assert.deepEqual(shown(t).slice(-3).map((e) => [e.kind, e.seat, e.target]),
    [["attack", 1, undefined], ["attack", 2, undefined], ["attack", 0, 3]], "logged by the attacking seat");
  const preview = t.view.computed.combat;
  assert.ok(preview && "life" in preview);
  t.act({ type: "combat-damage" });
  const f = t.view.session.frame;
  assert.equal(f.life, preview.life);
  assert.deepEqual([f.life, seat(t, 3).life], [40 - 1 - 1, 40 - 6]);
  assert.deepEqual([f.player.monarch, seat(t, 3).initiative], [true, true], "designations move only by hand");
  assert.deepEqual(shown(t).filter((e) => e.kind === "combat-damage").map((e) => [e.seat, e.target, e.value]),
    [[0, 3, 6], [1, undefined, 1], [2, undefined, 1]]);
  assert.ok([ball, hawk, elf].every((id) => f.objects[id].attacking === null));
  // Giving an attacker to the player it attacks clears its mark.
  t.act({ type: "next-turn" });
  t.act({ type: "attack", ids: [hawk], defender: 2 });
  t.act({ type: "control", ids: [hawk], seat: 2 });
  assert.equal(t.view.session.frame.objects[hawk].attacking, null);
  // A dummy's attack on you survives a save and read back.
  t.act({ type: "tap", ids: [hawk], tapped: false });
  t.act({ type: "attack", ids: [hawk], defender: 0 });
  assert.equal(reload(t).frame.objects[hawk].attacking, 0);
  // A card put onto a dummy's board is a move, then control, as one step.
  const card = ids(t).hand[0]!;
  const steps = t.view.session.log.length;
  t.act({ type: "batch", actions: [{ type: "move", ids: [card], zone: "battlefield" }, { type: "control", ids: [card], seat: 3 }] });
  assert.equal(t.view.session.frame.objects[card].controller, 3);
  assert.equal(new Set(t.view.session.log.slice(steps).map((e) => e.step)).size, 1);
  // A drop is all or nothing: a part the server refuses leaves every card where it was.
  const held = ids(t).hand[0]!, before = t.view.session.frame.step;
  assert.throws(() => t.act({ type: "batch", actions: [
    { type: "move", ids: [held], zone: "battlefield" }, { type: "control", ids: [held, card], seat: 9 }] }));
  assert.deepEqual([ids(t).hand.includes(held), t.view.session.frame.objects[card].controller, t.view.session.frame.step], [true, 3, before]);
});

test("partner commanders' damage is tracked separately, and 21 from one decides nothing", () => {
  const db = sharedDb, deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-kenrith", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  let view = startPlaytest(db, OWNER, deck, { mode: "practice" });
  const act = (action: PlaytestAction) =>
    (view = changePlaytest(db, OWNER, deck, { session_id: view.session.id, expected_version: view.session.version, action }));
  act({ type: "keep" });
  act({ type: "opponents", count: 1 });
  const [a, k] = view.session.frame.zones.command;
  act({ type: "move", ids: [a, k], zone: "battlefield" });
  act({ type: "commander-damage", seat: 1, id: a, delta: 17 });
  act({ type: "commander-damage", seat: 1, id: k, delta: 15 });
  act({ type: "attack", ids: [a, k], defender: 1 });
  act({ type: "combat-damage" });
  const o = view.session.frame.opponents[0];
  assert.deepEqual(o.commander_damage, { [a]: 21, [k]: 20 });
  // Losing is the engine's to decide; the table only records the tally.
  assert.equal(o.defeated_turn, null);
  assert.ok(!view.session.log.some((e) => e.kind === "defeat"));
});

test("your own commander under a dummy's control tallies commander damage against you (CR 903.10a)", () => {
  const t = table([], 2);
  const atraxa = commander(t);
  t.act({ type: "control", ids: [atraxa], seat: 1 });
  t.act({ type: "attack", ids: [atraxa], defender: 0 });
  const preview = t.view.computed.combat;
  assert.ok(preview && "life" in preview);
  assert.deepEqual([preview.life, preview.commander_damage], [36, { [atraxa]: 4 }]);
  t.act({ type: "combat-damage" });
  assert.deepEqual([t.view.session.frame.life, t.view.session.frame.player.commander_damage], [36, { [atraxa]: 4 }]);
  t.act({ type: "commander-damage", seat: 0, id: atraxa, delta: 17 });
  assert.deepEqual(t.view.session.frame.player.commander_damage, { [atraxa]: 21 });
  assert.ok(!t.view.session.log.some((e) => e.kind === "defeat"), "21 decides nothing");
  assert.deepEqual(reload(t).frame.player.commander_damage, { [atraxa]: 21 });
});

test("a seat is marked out by hand in one undoable step: its tokens go, your permanents come back, marks on it clear", () => {
  const t = table(["id-ball", "id-squadron-hawk"], 3);
  const [ball, hawk] = field(t, "id-ball", "id-squadron-hawk");
  t.act({ type: "token", oracle_id: "id-llanowar", for: 2 });
  const soldier = ids(t).battlefield.at(-1)!;
  t.act({ type: "control", ids: [ball], seat: 2 });
  t.act({ type: "attack", ids: [hawk], defender: 2 });
  // Life and poison decide nothing: the engine will.
  t.act({ type: "life", value: 0, seat: 2 });
  t.act({ type: "player-counter", name: "poison", delta: 10, seat: 2 });
  t.act({ type: "life", value: -5 });
  assert.deepEqual([seat(t, 2).defeated_turn, t.view.session.frame.life], [null, -5]);
  const steps = t.view.session.past.length;
  t.act({ type: "out", seat: 2 });
  let f = t.view.session.frame;
  assert.equal(seat(t, 2).defeated_turn, 1);
  assert.equal(f.objects[soldier], undefined, "the tokens it owns go with it");
  assert.equal(f.objects[ball].controller, 0, "control it took ends");
  assert.equal(f.objects[hawk].attacking, null, "marks on it clear");
  assert.deepEqual(shown(t).at(-1), { ...shown(t).at(-1), kind: "defeat", target: 2 });
  assert.equal(shown(t).at(-1)!.name, undefined);
  assert.equal(t.view.session.past.length, steps + 1);
  // A seat out of the game takes nothing more.
  for (const action of [{ type: "attack", ids: [hawk], defender: 2 }, { type: "control", ids: [hawk], seat: 2 },
    { type: "token", oracle_id: "id-llanowar", for: 2 }, { type: "life", value: 5, seat: 2 }, { type: "out", seat: 2 }] as PlaytestAction[])
    assert.throws(() => t.act(action), /left the game/);
  assert.throws(() => t.act({ type: "out", seat: 0 } as PlaytestAction));
  // Undo brings it all back.
  t.act({ type: "undo" });
  f = t.view.session.frame;
  assert.deepEqual([seat(t, 2).defeated_turn, f.objects[soldier]?.owner, f.objects[ball].controller, f.objects[hawk].attacking], [null, 2, 2, 2]);
});

test("control and tokens for opponents: owners never change, and tokens leaving the battlefield cease to exist", () => {
  const t = table(["id-squadron-hawk"], 3);
  const [hawk] = field(t, "id-squadron-hawk");
  assert.throws(() => t.act({ type: "control", ids: [ids(t).library[0]], seat: 1 }), /on the battlefield/);
  assert.throws(() => t.act({ type: "control", ids: [hawk], seat: 4 }), /not at this table/);
  t.act({ type: "control", ids: [hawk], seat: 1 });
  assert.deepEqual([t.view.session.frame.objects[hawk].owner, t.view.session.frame.objects[hawk].controller], [0, 1]);
  assert.deepEqual([shown(t).at(-1)!.kind, shown(t).at(-1)!.target], ["control", 1]);
  t.act({ type: "control", ids: [hawk], seat: 0 });
  assert.deepEqual([shown(t).at(-1)!.kind, shown(t).at(-1)!.target], ["control", undefined]);
  // Cards go to their owner's zones (CR 400.3); control ends with the move.
  t.act({ type: "control", ids: [hawk], seat: 3 });
  t.act({ type: "move", ids: [hawk], zone: "graveyard" });
  assert.equal(t.view.session.frame.objects[hawk].controller, 0);
  assert.ok(ids(t).graveyard.includes(hawk));
  // A token created for an opponent is theirs (CR 111.2); you can take it.
  t.act({ type: "token", oracle_id: "id-llanowar", for: 1 });
  const soldier = ids(t).battlefield.at(-1)!;
  assert.deepEqual([t.view.session.frame.objects[soldier].owner, t.view.session.frame.objects[soldier].controller], [1, 1]);
  assert.equal(shown(t).at(-1)!.target, 1);
  t.act({ type: "token", copy_id: soldier, for: 2 });
  assert.equal(t.view.session.frame.objects[ids(t).battlefield.at(-1)!].owner, 2);
  t.act({ type: "control", ids: [soldier], seat: 0 });
  t.act({ type: "counter", id: soldier, name: "+1/+1", delta: 1 });
  t.act({ type: "move", ids: [soldier], zone: "exile" });
  assert.equal(t.view.session.frame.objects[soldier], undefined, "CR 111.7");
  assert.ok(!ids(t).exile.includes(soldier));
  // Your own tokens too.
  t.act({ type: "token", oracle_id: "id-llanowar" });
  const mine = ids(t).battlefield.at(-1)!;
  t.act({ type: "move", ids: [mine], zone: "hand" });
  assert.equal(t.view.session.frame.objects[mine], undefined);
  assert.equal(reload(t).frame.objects[mine], undefined);
});

test("monarch and initiative move by hand between any players, one holder each (CR 725.3, 726.3)", () => {
  const t = table([], 3);
  t.act({ type: "designation", name: "monarch", value: true });
  t.act({ type: "designation", name: "monarch", value: true, seat: 3 });
  assert.deepEqual([t.view.session.frame.player.monarch, seat(t, 3).monarch], [false, true]);
  t.act({ type: "designation", name: "initiative", value: true, seat: 1 });
  t.act({ type: "designation", name: "initiative", value: true, seat: 2 });
  assert.deepEqual(t.view.session.frame.opponents.map((o) => o.initiative), [false, true, false]);
  // Removing seats is one undoable step; removed seats leave the game.
  t.act({ type: "token", oracle_id: "id-llanowar", for: 3 });
  const soldier = ids(t).battlefield.at(-1)!;
  t.act({ type: "opponents", count: 2 });
  assert.equal(t.view.session.frame.objects[soldier], undefined);
  assert.equal(t.view.session.frame.player.monarch, false, "nothing passes it on by itself");
  t.act({ type: "undo" });
  assert.equal(seat(t, 3).monarch, true);
  assert.ok(t.view.session.frame.objects[soldier]);
});

test("the saved session rejects impossible opponent state", () => {
  for (const edit of [
    (f: any) => { f.opponents = []; f.objects[f.zones.battlefield[0]].controller = 2; },
    (f: any) => { f.objects[f.zones.hand[0]].owner = 1; },
    (f: any) => { f.objects[f.zones.battlefield[0]].attacking = 1; f.objects[f.zones.battlefield[0]].controller = 1; },
    (f: any) => { f.objects[f.zones.hand[0]].attacking = 1; },
    (f: any) => { f.opponents[0].commander_damage = { [f.zones.battlefield[0]]: 3 }; },
    (f: any) => { f.objects[f.zones.battlefield[0]].attacking = 2; f.opponents[1].defeated_turn = 1; },
  ]) {
    const t = table([], 3);
    field(t, "id-forest");
    store(t, (stored) => edit(stored.frame));
    assert.throws(() => getPlaytest(t.db, OWNER, t.deck), /start a new session/);
  }
});

test("an action that would cross a stored bound is refused whole; the session still reads and undoes", () => {
  const t = table(["id-ball"], 3);
  const atraxa = commander(t);
  const [ball] = field(t, "id-ball");
  t.act({ type: "edit", id: atraxa, power: "1000001", toughness: "1" });
  t.act({ type: "attack", ids: [atraxa, ball], defender: 1 });
  const before = structuredClone(t.view.session);
  assert.throws(() => t.act({ type: "combat-damage" }), /past what the table can track/);
  // Nothing moved: the opponent, the tally, the attackers, the log and the history.
  const read = reload(t);
  assert.deepEqual([read.frame, read.past.length, read.log], [before.frame, before.past.length, before.log]);
  // Life bounds hold too, across several attackers at once.
  t.act({ type: "edit", id: atraxa, power: "600000", toughness: "1" });
  t.act({ type: "edit", id: ball, power: "600000", toughness: "1" });
  assert.throws(() => t.act({ type: "combat-damage" }), /past what the table can track/);
  assert.equal(seat(t, 1).life, 40);
  t.act({ type: "undo" });
  assert.equal(reload(t).frame.objects[ball].power, null);
  t.act({ type: "edit", id: atraxa, power: "5", toughness: "5" });
  t.act({ type: "combat-damage" });
  assert.equal(reload(t).frame.opponents[0].life, 29);
});

test("a negative power past the stored bound is refused like a positive one; in range, 0 or less deals 0", () => {
  const t = table(["id-ball"], 3);
  const atraxa = commander(t);
  t.act({ type: "edit", id: atraxa, power: "-1000001", toughness: "1" });
  t.act({ type: "attack", ids: [atraxa], defender: 1 });
  const before = structuredClone(t.view.session);
  assert.throws(() => t.act({ type: "combat-damage" }), /past what the table can track/);
  // The mark stays and nothing else moved.
  const read = reload(t);
  assert.deepEqual([read.frame, read.past.length, read.log], [before.frame, before.past.length, before.log]);
  assert.equal(read.frame.objects[atraxa].attacking, 1);
  t.act({ type: "edit", id: atraxa, power: "-3", toughness: "1" });
  t.act({ type: "combat-damage" });
  const after = reload(t).frame;
  assert.deepEqual([after.opponents[0].life, after.opponents[0].commander_damage, after.objects[atraxa].attacking], [40, {}, null]);
});

test("a hand edit of a face-down commander's damage keeps its name private", () => {
  const t = table([], 3);
  const atraxa = ids(t).command[0];
  t.act({ type: "move", ids: [atraxa], zone: "battlefield", face_down: true });
  t.act({ type: "commander-damage", seat: 1, id: atraxa, delta: 4 });
  const entry = shown(t).at(-1)!;
  assert.deepEqual([entry.kind, entry.private, entry.labels, entry.delta], ["commander-damage", true, ["Face-down 1"], 4]);
  // The entry holds the public label alone, never the card.
  assert.ok(!JSON.stringify(entry).includes("id-atraxa"));
  // Face up, it is named like any other edit.
  t.act({ type: "face-down", ids: [atraxa], face_down: false });
  t.act({ type: "commander-damage", seat: 1, id: atraxa, delta: 1 });
  assert.deepEqual([shown(t).at(-1)!.private, shown(t).at(-1)!.cards], [undefined, ["id-atraxa"]]);
});

test("a face-down commander's attack and combat damage log no hidden card, only its label and amounts", () => {
  const t = table([], 2);
  const atraxa = ids(t).command[0];
  t.act({ type: "move", ids: [atraxa], zone: "battlefield", face_down: true });
  t.act({ type: "attack", ids: [atraxa], defender: 1 });
  t.act({ type: "combat-damage" });
  t.act({ type: "commander-damage", seat: 1, id: atraxa, delta: 1 });
  const name = t.view.session.cards["id-atraxa"]!.name;
  // Leaving the command zone was public; what it does face down is not.
  const since = t.view.session.log.slice(-3);
  assert.deepEqual(since.map((e) => e.kind), ["attack", "combat-damage", "commander-damage"]);
  for (const entry of since) assert.ok(!JSON.stringify(entry).includes("id-atraxa") && !JSON.stringify(entry).includes(name), JSON.stringify(entry));
  const damage = since.find((e) => e.kind === "combat-damage")!;
  assert.deepEqual([damage.private, damage.value, damage.amounts], [true, 2, [2]]);
  // The tally still counts it: it is still that commander.
  assert.equal(t.view.session.frame.opponents[0].commander_damage[atraxa], 3);
});

test("removing seats is refused while a removed seat controls a permanent you own", () => {
  const t = table(["id-squadron-hawk"], 3);
  const [hawk] = field(t, "id-squadron-hawk");
  t.act({ type: "control", ids: [hawk], seat: 3 });
  assert.throws(() => t.act({ type: "opponents", count: 2 }), /Opponent 3 controls a permanent you own/);
  assert.throws(() => t.act({ type: "opponents", count: 0 }), /Opponent 3/);
  assert.deepEqual([t.view.session.frame.opponents.length, t.view.session.frame.objects[hawk].controller], [3, 3]);
  // Seat 2 holding it does not block removing seat 3; taking it back unblocks.
  t.act({ type: "control", ids: [hawk], seat: 2 });
  t.act({ type: "opponents", count: 2 });
  assert.equal(t.view.session.frame.objects[hawk].controller, 2);
  t.act({ type: "control", ids: [hawk], seat: 0 });
  t.act({ type: "opponents", count: 0 });
  assert.equal(t.view.session.frame.objects[hawk].controller, 0);
  // A seat marked out still hands your permanent back.
  t.act({ type: "opponents", count: 1 });
  t.act({ type: "control", ids: [hawk], seat: 1 });
  t.act({ type: "out", seat: 1 });
  assert.equal(t.view.session.frame.objects[hawk].controller, 0);
});

test("a seat marked out ends only its own control effects", () => {
  const t = table(["id-squadron-hawk", "id-ball"], 3);
  const [hawk, ball] = field(t, "id-squadron-hawk", "id-ball");
  t.act({ type: "control", ids: [hawk, ball], seat: 1 });
  t.act({ type: "control", ids: [hawk], seat: 2 });
  assert.deepEqual(reload(t).frame.objects[hawk].control, [1, 2]);
  t.act({ type: "out", seat: 2 });
  let f = t.view.session.frame;
  assert.deepEqual([f.objects[hawk].controller, f.objects[ball].controller], [1, 1], "seat 1's effect still holds");
  // It survives save and undo.
  t.act({ type: "undo" });
  assert.deepEqual([reload(t).frame.objects[hawk].controller, reload(t).frame.objects[hawk].control], [2, [1, 2]]);
  t.act({ type: "redo" });
  assert.deepEqual(reload(t).frame.objects[hawk].controller, 1);
  // Seat 1 leaving too returns it to you; a later effect for you outlasts both.
  t.act({ type: "control", ids: [ball], seat: 0 });
  t.act({ type: "control", ids: [ball], seat: 3 });
  t.act({ type: "out", seat: 1 });
  f = t.view.session.frame;
  assert.deepEqual([f.objects[hawk].controller, f.objects[hawk].control, f.objects[ball].controller], [0, [], 3]);
  t.act({ type: "out", seat: 3 });
  assert.equal(t.view.session.frame.objects[ball].controller, 0);
  // Leaving the battlefield ends every effect (CR 400.7).
  t.act({ type: "move", ids: [ball], zone: "hand" });
  assert.deepEqual(t.view.session.frame.objects[ball].control, []);
});

test("an attack mark stays through face and lane changes, and clears only as its card leaves the battlefield or changes controller", () => {
  const t = table(["id-squadron-hawk"], 3);
  const [ring, hawk] = field(t, "id-solring", "id-squadron-hawk");
  t.act({ type: "face-down", ids: [ring], face_down: true });
  t.act({ type: "attack", ids: [ring, hawk], defender: 1 });
  t.act({ type: "face-down", ids: [ring], face_down: false });
  t.act({ type: "move", ids: [ring], zone: "battlefield", row: "permanents" });
  assert.equal(t.view.session.frame.objects[ring].attacking, 1);
  // The calculator still needs a power for each attacker: input, not a rule.
  assert.throws(() => t.act({ type: "combat-damage" }), /Sol Ring's power/);
  t.act({ type: "edit", id: ring, power: "2", toughness: "2" });
  t.act({ type: "combat-damage" });
  assert.deepEqual([seat(t, 1).life, shown(t).at(-1)!.value], [37, 3]);
  t.act({ type: "attack", ids: [ring, hawk], defender: 2 });
  t.act({ type: "control", ids: [hawk], seat: 1 });
  t.act({ type: "move", ids: [ring], zone: "hand" });
  assert.deepEqual([t.view.session.frame.objects[ring].attacking, t.view.session.frame.objects[hawk].attacking], [null, null]);
});
test("a step or version at the largest safe integer refuses the next edit; the session still reads", () => {
  const t = table();
  const [ring] = field(t, "id-solring");
  store(t, (stored) => { stored.frame.step = Number.MAX_SAFE_INTEGER; });
  // Tapping logs nothing, so only the frame's own step could cross the bound.
  assert.throws(() => t.act({ type: "tap", ids: [ring], tapped: true }), /past what the table can track/);
  assert.equal(reload(t).frame.step, Number.MAX_SAFE_INTEGER);
  store(t, (stored) => { stored.version = Number.MAX_SAFE_INTEGER; });
  const s = { session_id: t.view.session.id, expected_version: Number.MAX_SAFE_INTEGER };
  assert.throws(() => changePlaytest(t.db, OWNER, t.deck, { ...s, action: { type: "undo" } }), /saved too many times/);
  assert.throws(() => savePlaytestUi(t.db, OWNER, t.deck, { ...s, ui: { selected: [] } }), /saved too many times/);
  assert.equal(reload(t).version, Number.MAX_SAFE_INTEGER);
});

test("with an unset power and the largest safe version, the preview refuses for the power first, as combat damage does", () => {
  const t = table(["id-ball"], 1);
  const [ball] = field(t, "id-ball");
  t.act({ type: "attack", ids: [ball], defender: 1 });
  t.act({ type: "edit", id: ball, power: "*", toughness: "1" });
  store(t, (stored) => { stored.version = Number.MAX_SAFE_INTEGER; });
  const preview = getPlaytest(t.db, OWNER, t.deck)!.computed.combat;
  assert.ok(preview && "refused" in preview && /power/.test(preview.refused), JSON.stringify(preview));
  const s = { session_id: t.view.session.id, expected_version: Number.MAX_SAFE_INTEGER };
  assert.throws(() => changePlaytest(t.db, OWNER, t.deck, { ...s, action: { type: "combat-damage" } }),
    (e: Error) => e.message === preview.refused);
});

test("at the largest safe version the combat preview shows the same refusal as combat damage", () => {
  const t = table(["id-ball"], 1);
  const [ball] = field(t, "id-ball");
  t.act({ type: "attack", ids: [ball], defender: 1 });
  store(t, (stored) => { stored.version = Number.MAX_SAFE_INTEGER; });
  const preview = getPlaytest(t.db, OWNER, t.deck)!.computed.combat;
  const s = { session_id: t.view.session.id, expected_version: Number.MAX_SAFE_INTEGER };
  assert.throws(() => changePlaytest(t.db, OWNER, t.deck, { ...s, action: { type: "combat-damage" } }),
    (e: Error) => !!preview && "refused" in preview && e.message === preview.refused);
});

test("a session saved before control history keeps who controls each permanent, in every frame", () => {
  const t = table(["id-squadron-hawk"], 3);
  const [hawk] = field(t, "id-squadron-hawk");
  t.act({ type: "control", ids: [hawk], seat: 2 });
  t.act({ type: "tap", ids: [hawk], tapped: true });
  t.act({ type: "undo" });
  storeFramed(t, (stored) => {
    for (const f of [stored.frame, ...stored.past, ...stored.future])
      for (const o of Object.values(f.objects) as Record<string, unknown>[]) delete o.control;
  });
  const read = reload(t);
  assert.deepEqual([read.frame.objects[hawk].control, read.future[0].objects[hawk].control, read.past.at(-1)!.objects[hawk].control], [[2], [2], []]);
  // Seat 2 marked out returns it to you, as it would have before the save.
  t.act({ type: "out", seat: 2 });
  assert.deepEqual([t.view.session.frame.objects[hawk].controller, t.view.session.frame.objects[hawk].control], [0, []]);
});

test("the opponent count a new game seats is the one last chosen, whichever session saved last", () => {
  const t = table();
  const other = newDeck(t.db);
  add(t.db, other, "id-forest", { quantity: 20 });
  const b = startPlaytest(t.db, OWNER, other, { mode: "practice" });
  t.act({ type: "opponents", count: 2 });
  changePlaytest(t.db, OWNER, other, { session_id: b.session.id, expected_version: b.session.version, action: { type: "opponents", count: 1 } });
  // Deck A saves last, still with two seats; the last choice was one.
  t.act({ type: "draw", count: 1 });
  const again = startPlaytest(t.db, OWNER, t.deck, { mode: "practice", replace: true, session_id: t.view.session.id, expected_version: t.view.session.version });
  assert.equal(again.session.frame.opponents.length, 1);
  // Choosing none is remembered too.
  const none = changePlaytest(t.db, OWNER, t.deck, { session_id: again.session.id, expected_version: again.session.version, action: { type: "opponents", count: 0 } });
  assert.equal(startPlaytest(t.db, OWNER, t.deck, { mode: "practice", replace: true, session_id: none.session.id, expected_version: none.session.version }).session.frame.opponents.length, 0);
  // Choosing the count a table already has is still the choice for the next game.
  const seated = getPlaytest(t.db, OWNER, t.deck)!;
  const two = changePlaytest(t.db, OWNER, t.deck, { session_id: seated.session.id, expected_version: seated.session.version, action: { type: "opponents", count: 2 } });
  const b2 = getPlaytest(t.db, OWNER, other)!;
  changePlaytest(t.db, OWNER, other, { session_id: b2.session.id, expected_version: b2.session.version, action: { type: "opponents", count: 1 } });
  const a = getPlaytest(t.db, OWNER, t.deck)!;
  const same = changePlaytest(t.db, OWNER, t.deck, { session_id: a.session.id, expected_version: a.session.version, action: { type: "opponents", count: 2 } });
  assert.equal(same.session.version, a.session.version);
  assert.equal(two.session.frame.opponents.length, 2);
  assert.equal(startPlaytest(t.db, OWNER, t.deck, { mode: "practice", replace: true, session_id: same.session.id, expected_version: same.session.version }).session.frame.opponents.length, 2);
});

test("the combat preview is combat damage dealt to a copy: the same totals, or the same refusal", () => {
  const t = table(["id-ball"], 2);
  const atraxa = commander(t);
  const [ball] = field(t, "id-ball");
  // Read afresh after each action: the view is replaced.
  const combat = () => t.view.computed.combat;
  assert.equal(combat(), null);
  t.act({ type: "attack", ids: [atraxa], defender: 1 });
  t.act({ type: "attack", ids: [ball], defender: 2 });
  t.act({ type: "edit", id: ball, power: "1000001", toughness: "1" });
  const refused = combat();
  assert.ok(refused && "refused" in refused);
  assert.throws(() => t.act({ type: "combat-damage" }), (e: Error) => e.message === refused.refused);
  t.act({ type: "edit", id: ball, power: "-3", toughness: "1" });
  const preview = combat();
  assert.ok(preview && "opponents" in preview);
  t.act({ type: "combat-damage" });
  const after = t.view.session.frame.opponents;
  assert.deepEqual(preview.opponents, after.map((o) => ({ life: o.life, commander_damage: o.commander_damage })));
  assert.deepEqual([after[0].life, after[1].life], [36, 40]);
  assert.equal(combat(), null);
});

/** The ids a seat owns in one zone, in zone order. */
function seatZone(view: PlaytestView, zone: keyof PlaytestView["session"]["frame"]["zones"], seat: number) {
  const f = view.session.frame;
  return f.zones[zone].filter((id) => f.objects[id].owner === seat);
}
function otherDeck(db: ReturnType<typeof testDb>) {
  const deck = newDeck(db);
  add(db, deck, "id-kenrith", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 15 });
  add(db, deck, "id-rats", { quantity: 1 });
  return deck;
}

test("an opponent plays one of your decks: its own library, hand, command zone and opening hand, at 40 life", () => {
  const t = table([], 2), other = otherDeck(t.db);
  const yourHand = seatZone(t.view, "hand", 0), yourLibrary = seatZone(t.view, "library", 0);
  t.act({ type: "life", value: 31, seat: 1 });
  t.act({ type: "seat-deck", seat: 1, deck_id: other });
  let f = t.view.session.frame;
  assert.deepEqual(f.opponents[0]!.deck, { id: other, name: f.opponents[0]!.deck!.name });
  assert.equal(f.opponents[0]!.life, 40);
  assert.deepEqual(f.opponents[0]!.opening, { stage: "choosing", mulligans: 0, bottom: [] });
  assert.equal(seatZone(t.view, "hand", 1).length, 7);
  assert.equal(seatZone(t.view, "library", 1).length, 9);
  assert.deepEqual(seatZone(t.view, "command", 1).map((id) => f.objects[id].oracle_id), ["id-kenrith"]);
  for (const id of [...seatZone(t.view, "hand", 1), ...seatZone(t.view, "library", 1)])
    assert.deepEqual([f.objects[id].owner, f.objects[id].controller], [1, 1]);
  // Your own zones are untouched; the seat's opening comes before play.
  assert.deepEqual([seatZone(t.view, "hand", 0), seatZone(t.view, "library", 0)], [yourHand, yourLibrary]);
  assert.deepEqual(t.view.computed.seats, [{ bottom_required: 0, can_keep: true, can_mulligan: true }, null]);
  assert.throws(() => t.act({ type: "draw", count: 1 }), /Keep Opponent 1's opening hand/);
  assert.throws(() => t.act({ type: "keep", seat: 2 }), /Opponent 2 plays no deck/);
  t.act({ type: "mulligan", seat: 1 });
  assert.equal(t.view.session.frame.opponents[0]!.opening!.mulligans, 1);
  assert.equal(seatZone(t.view, "hand", 1).length, 7);
  t.act({ type: "keep", seat: 1 });
  assert.throws(() => t.act({ type: "mulligan", seat: 1 }), /Opponent 1 has kept an opening hand/);
  // A draw is the seat's, private to it.
  const top = seatZone(t.view, "library", 1)[0]!;
  t.act({ type: "draw", count: 1, seat: 1 });
  assert.ok(seatZone(t.view, "hand", 1).includes(top));
  assert.deepEqual(seatZone(t.view, "hand", 0), yourHand);
  const drew = t.view.session.log.at(-1)!;
  assert.deepEqual([drew.kind, drew.seat, drew.private], ["draw", 1, true]);
  // Each card goes to its owner's zone, whoever controls it (CR 400.3).
  t.act({ type: "move", ids: [top], zone: "battlefield" });
  t.act({ type: "control", ids: [top], seat: 0 });
  t.act({ type: "move", ids: [top], zone: "graveyard" });
  f = t.view.session.frame;
  assert.deepEqual([f.objects[top].owner, f.objects[top].controller], [1, 1]);
  assert.deepEqual(seatZone(t.view, "graveyard", 1), [top]);
  // A library position counts the owner's cards.
  t.act({ type: "move", ids: [top], zone: "library", index: 1 });
  assert.equal(seatZone(t.view, "library", 1)[1], top);
  t.act({ type: "shuffle", seat: 1 });
  t.act({ type: "mill", count: 2, seat: 1 });
  assert.deepEqual(seatZone(t.view, "library", 0), yourLibrary);
  assert.equal(seatZone(t.view, "graveyard", 1).length, 2);
});

test("turns pass in seat order among you and deck seats; only your turns count, and the new active player's permanents untap", () => {
  const t = table([], 2);
  t.act({ type: "seat-deck", seat: 2, deck_id: t.deck });
  t.act({ type: "keep", seat: 2 });
  const [mine] = seatZone(t.view, "hand", 0), [theirs] = seatZone(t.view, "hand", 2);
  t.act({ type: "move", ids: [mine!, theirs!], zone: "battlefield" });
  t.act({ type: "token", oracle_id: "id-llanowar", for: 1 });
  const token = t.view.session.frame.zones.battlefield.at(-1)!;
  t.act({ type: "tap", ids: [mine!, theirs!, token], tapped: true });
  const tapped = () => [mine!, theirs!, token].map((id) => t.view.session.frame.objects[id].tapped);
  t.act({ type: "next-turn" });
  assert.deepEqual([t.view.session.frame.active, t.view.session.frame.turn], [2, 1]);
  assert.deepEqual(tapped(), [true, false, true]);
  t.act({ type: "tap", ids: [theirs!], tapped: true });
  t.act({ type: "untap-all", seat: 2 });
  assert.deepEqual(tapped(), [true, false, true]);
  t.act({ type: "next-turn" });
  // Back to you: your permanents and the board-only seat's untap.
  assert.deepEqual([t.view.session.frame.active, t.view.session.frame.turn], [0, 2]);
  assert.deepEqual(tapped(), [false, false, false]);
  t.act({ type: "undo" });
  assert.deepEqual([t.view.session.frame.active, t.view.session.frame.turn], [2, 1]);
  // A seat out of the game takes no more turns, and its cards leave.
  t.act({ type: "redo" });
  t.act({ type: "out", seat: 2 });
  t.act({ type: "next-turn" });
  assert.deepEqual([t.view.session.frame.active, t.view.session.frame.turn], [0, 3]);
  assert.equal(Object.values(t.view.session.frame.objects).filter((o) => o.owner === 2).length, 0);
});

test("a seat's deck is one of yours: clearing it takes its cards and keeps its tokens; another user's deck is refused", () => {
  const t = table([], 1);
  t.act({ type: "seat-deck", seat: 1, deck_id: t.deck });
  t.act({ type: "keep", seat: 1 });
  t.act({ type: "token", oracle_id: "id-llanowar", for: 1 });
  const commander = seatZone(t.view, "command", 1)[0]!;
  t.act({ type: "move", ids: [commander], zone: "battlefield" });
  t.act({ type: "attack", ids: [commander], defender: 0 });
  t.act({ type: "combat-damage" });
  assert.ok(t.view.session.frame.player.commander_damage[commander]);
  t.act({ type: "seat-deck", seat: 1, deck_id: null });
  const f = t.view.session.frame;
  assert.deepEqual(Object.values(f.objects).filter((o) => o.owner === 1).map((o) => o.token), [true]);
  assert.deepEqual([f.opponents[0]!.deck, f.opponents[0]!.opening], [null, null]);
  assert.deepEqual(f.player.commander_damage, {});
  assert.deepEqual(t.view.session.log.at(-1), { ...t.view.session.log.at(-1), kind: "deck", target: 1, on: false });
  t.db.exec("INSERT INTO users (id,handle,display_name) VALUES (2,'second','Second')");
  const theirs = newDeck(t.db);
  t.db.prepare("UPDATE decks SET user_id = 2 WHERE id = ?").run(theirs);
  assert.throws(() => t.act({ type: "seat-deck", seat: 1, deck_id: theirs }), /There is no deck/);
  assert.throws(() => t.act({ type: "seat-deck", seat: 2, deck_id: t.deck }), /not at this table/);
});

test("a deck seat marked out takes its commander's damage tally with it, and the session still reads, undoes and redoes", () => {
  const t = table([], 1);
  t.act({ type: "seat-deck", seat: 1, deck_id: t.deck });
  t.act({ type: "keep", seat: 1 });
  const commander = seatZone(t.view, "command", 1)[0]!;
  t.act({ type: "move", ids: [commander], zone: "battlefield" });
  t.act({ type: "attack", ids: [commander], defender: 0 });
  t.act({ type: "combat-damage" });
  assert.ok(t.view.session.frame.player.commander_damage[commander]);
  t.act({ type: "out", seat: 1 });
  assert.deepEqual(t.view.session.frame.player.commander_damage, {});
  assert.deepEqual(getPlaytest(t.db, OWNER, t.deck)!.session.frame.player.commander_damage, {});
  t.act({ type: "undo" });
  assert.ok(getPlaytest(t.db, OWNER, t.deck)!.session.frame.player.commander_damage[commander]);
  t.act({ type: "redo" });
  assert.equal(getPlaytest(t.db, OWNER, t.deck)!.session.frame.opponents[0]!.defeated_turn, t.view.session.frame.turn);
});

test("a mulligan mode change starts every seat still choosing over, so none is left unable to keep", () => {
  const db = sharedDb, deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  let view = startPlaytest(db, OWNER, deck, { mode: "practice" });
  const act = (action: PlaytestAction) =>
    (view = changePlaytest(db, OWNER, deck, { session_id: view.session.id, expected_version: view.session.version, action }));
  act({ type: "opponents", count: 1 });
  act({ type: "seat-deck", seat: 1, deck_id: deck });
  for (let i = 0; i < 9; i++) act({ type: "mulligan", seat: 1 });
  act({ type: "mode", mode: "commander" });
  assert.deepEqual(view.session.frame.opponents[0]!.opening, { stage: "choosing", mulligans: 0, bottom: [] });
  assert.deepEqual(view.computed.seats, [{ bottom_required: 0, can_keep: true, can_mulligan: true }]);
  act({ type: "keep", seat: 1 });
  act({ type: "keep" });
});

test("proliferate reaches each chosen opponent's player counters, by seat", () => {
  const t = table([], 2);
  t.act({ type: "player-counter", name: "poison", delta: 2, seat: 1 });
  t.act({ type: "player-counter", name: "energy", delta: 1, seat: 2 });
  t.act({ type: "proliferate", ids: [], player: false, seats: [1] });
  const [one, two] = t.view.session.frame.opponents;
  assert.deepEqual([one!.counters, two!.counters], [{ poison: 3 }, { energy: 1 }]);
  assert.deepEqual(t.view.session.log.at(-1), { ...t.view.session.log.at(-1), kind: "player-counter", name: "poison", delta: 1, target: 1 });
  assert.throws(() => t.act({ type: "proliferate", ids: [], player: false, seats: [0] } as PlaytestAction));
  t.act({ type: "out", seat: 2 });
  assert.throws(() => t.act({ type: "proliferate", ids: [], player: false, seats: [2] }), /left the game/);
});

test("a session saved before seat decks loads with board-only seats; a board-only seat owning a card is refused", () => {
  const t = table([], 1);
  t.act({ type: "draw", count: 1 });
  storeFramed(t, (stored) => {
    for (const f of [stored.frame, ...stored.past]) {
      delete f.active;
      for (const o of f.opponents) for (const key of ["deck", "opening", "top_revealed"]) delete o[key];
    }
  });
  const read = getPlaytest(t.db, OWNER, t.deck)!.session;
  assert.equal(read.frame.active, 0);
  assert.deepEqual([read.frame.opponents[0]!.deck, read.frame.opponents[0]!.opening, read.frame.opponents[0]!.top_revealed], [null, null, false]);
  t.act({ type: "seat-deck", seat: 1, deck_id: t.deck });
  store(t, (stored) => { stored.frame.opponents[0].deck = null; });
  assert.throws(() => getPlaytest(t.db, OWNER, t.deck), /start a new session/);
});

test("the turn's step is saved with each frame: steps draw and untap on request, next turn lands on untap, older sessions sit in main", () => {
  const t = table([], 1);
  const f = () => t.view.session.frame;
  assert.equal(f().phase, "main");
  const land = f().zones.hand.find((id) => f().objects[id].oracle_id === "id-forest")!;
  t.act({ type: "move", ids: [land], zone: "battlefield", intent: "land" });
  t.act({ type: "tap", ids: [land], tapped: true });
  // Next turn passes to the next seat that takes turns (only you here) and
  // lands on untap; untap: false leaves permanents tapped.
  t.act({ type: "next-turn", untap: false });
  assert.deepEqual([f().turn, f().phase, f().objects[land].tapped], [2, "untap", true]);
  // Stepping can draw for the active seat, as one undo step.
  const hand = f().zones.hand.length;
  t.act({ type: "next-turn" });
  assert.deepEqual([f().turn, f().objects[land].tapped], [3, false]);
  t.act({ type: "phase", phase: "draw", draw: true });
  assert.deepEqual([f().phase, f().zones.hand.length], ["draw", hand + 1]);
  assert.equal(t.view.session.log.at(-1)!.kind, "draw");
  t.act({ type: "undo" });
  assert.deepEqual([f().phase, f().zones.hand.length], ["untap", hand]);
  t.act({ type: "redo" });
  t.act({ type: "phase", phase: "main" });
  assert.deepEqual([f().phase, f().zones.hand.length], ["main", hand + 1]);
  // A turn that began without untapping untaps on request.
  t.act({ type: "tap", ids: [land], tapped: true });
  t.act({ type: "next-turn", untap: false });
  t.act({ type: "phase", phase: "untap", untap: true });
  assert.deepEqual([f().phase, f().objects[land].tapped], ["untap", false]);
  t.act({ type: "next-turn" });
  assert.equal(f().phase, "untap");
  // A session saved before the step tracker reads every frame as main.
  storeFramed(t, (stored) => { for (const fr of [stored.frame, ...stored.past]) delete fr.phase; });
  const read = framed(t);
  assert.ok([read.frame, ...read.past].every((fr) => fr.phase === "main"));
  t.act({ type: "phase", phase: "combat" });
  t.act({ type: "undo" });
  assert.equal(f().phase, "main");
});

test("step automation runs at most once a turn: stepping back and forward again neither draws nor untaps twice, undo restores it, older frames have run none", () => {
  const t = table([], 1);
  const f = () => t.view.session.frame;
  const land = f().zones.hand.find((id) => f().objects[id].oracle_id === "id-forest")!;
  t.act({ type: "move", ids: [land], zone: "battlefield", intent: "land" });
  t.act({ type: "next-turn" });
  assert.deepEqual(f().fired, { untap: true, draw: false });
  const hand = f().zones.hand.length;
  t.act({ type: "phase", phase: "upkeep" });
  t.act({ type: "phase", phase: "draw", draw: true });
  t.act({ type: "phase", phase: "upkeep" });
  t.act({ type: "phase", phase: "draw", draw: true });
  assert.equal(f().zones.hand.length, hand + 1);
  // Untap already happened with the turn; tapping and stepping back keeps it tapped.
  t.act({ type: "tap", ids: [land], tapped: true });
  t.act({ type: "phase", phase: "untap", untap: true });
  assert.equal(f().objects[land].tapped, true);
  // Undo past the draw restores the record with the cards, so it draws again.
  for (let i = 0; i < 5; i++) t.act({ type: "undo" });
  assert.deepEqual([f().phase, f().zones.hand.length, f().fired.draw], ["upkeep", hand, false]);
  t.act({ type: "phase", phase: "draw", draw: true });
  assert.equal(f().zones.hand.length, hand + 1);
  // The next turn starts a fresh record.
  t.act({ type: "next-turn", untap: false });
  assert.deepEqual(f().fired, { untap: false, draw: false });
  // A frame saved before the record has run nothing.
  storeFramed(t, (stored) => { for (const fr of [stored.frame, ...stored.past]) delete fr.fired; });
  assert.ok([framed(t).frame, ...framed(t).past]
    .every((fr) => !fr.fired.untap && !fr.fired.draw));
});

test("an active seat that leaves keeps its turn without acting: the step moves, nothing draws or untaps, and next turn passes on", () => {
  for (const leave of [{ type: "out", seat: 1 }, { type: "seat-deck", seat: 1, deck_id: null }] as PlaytestAction[]) {
    const t = table([], 2);
    const f = () => t.view.session.frame;
    t.act({ type: "seat-deck", seat: 1, deck_id: t.deck });
    t.act({ type: "keep", seat: 1 });
    t.act({ type: "next-turn" });
    assert.equal(f().active, 1);
    t.act({ type: "phase", phase: "upkeep" });
    t.act(leave);
    const before = JSON.stringify(f().zones);
    t.act({ type: "phase", phase: "draw", draw: true });
    assert.deepEqual([f().phase, JSON.stringify(f().zones)], ["draw", before]);
    t.act({ type: "next-turn" });
    assert.deepEqual([f().active, f().turn], [0, 2]);
  }
});

test("a new game is one undo step under the table's rule, dealt from the saved deck", () => {
  const t = table([], 2);
  t.act({ type: "draw", count: 2 });
  const before = t.view.session;
  // The saved deck changes after the game began.
  add(t.db, t.deck, "id-ball");
  t.act({ type: "new-game" });
  let s = t.view.session;
  assert.equal(s.id, before.id);
  assert.equal(s.frame.opening.stage, "choosing");
  assert.equal(s.frame.opening.mode, "practice");
  assert.equal(s.frame.turn, 0);
  assert.equal(s.frame.zones.hand.length, 7);
  assert.deepEqual(s.frame.stats, { drawn: 0, lands: 0, spells: 0, since_turn: null });
  assert.deepEqual(s.frame.opponents.map((o) => [o.life, o.deck]), [[40, null], [40, null]]);
  assert.ok(Object.values(s.frame.objects).some((o) => o.oracle_id === "id-ball"));
  const revision = s.deck_revision;
  assert.ok(revision > before.deck_revision);
  assert.deepEqual(s.frame.game, { step: before.frame.step + 1, deck_revision: revision });
  // No log entry, so clients older than it still read the log.
  assert.deepEqual(s.log, before.log);
  assert.ok(t.view.computed.can_undo);
  // Undo restores the old game whole, with the revision it was dealt from;
  // redo deals the new one again.
  t.act({ type: "undo" });
  s = t.view.session;
  assert.deepEqual(s.frame, { ...before.frame, game: { step: 0, deck_revision: before.deck_revision } });
  assert.equal(s.deck_revision, before.deck_revision);
  assert.ok(s.cards["id-ball"]);
  t.act({ type: "redo" });
  assert.equal(t.view.session.frame.opening.stage, "choosing");
  assert.equal(t.view.session.deck_revision, revision);
  // Allowed while a hand is still being chosen, as often as wanted.
  t.act({ type: "new-game" });
  assert.equal(t.view.session.frame.zones.hand.length, 7);
  // Back in the first game, an observation drafted now names its revision.
  t.act({ type: "undo" });
  s = t.act({ type: "undo" }).session;
  assert.equal(s.deck_revision, before.deck_revision);
  const saved = savePlaytestUi(t.db, OWNER, t.deck, { session_id: s.id, expected_version: s.version, ui: { draft: { text: "Too slow", oracle_id: null, request_id: s.ui.draft.request_id } } });
  assert.equal(saved.session.ui.draft.deck_revision, before.deck_revision);
});

test("a new game seats the opponent count last chosen on any deck, as a fresh start does", () => {
  const a = table([], 2);
  const db = a.db, other = newDeck(db);
  add(db, other, "id-atraxa", { role: "commander" });
  add(db, other, "id-forest", { quantity: 20 });
  let b = startPlaytest(db, OWNER, other, { mode: "commander" });
  b = changePlaytest(db, OWNER, other, { session_id: b.session.id, expected_version: b.session.version, action: { type: "opponents", count: 1 } });
  assert.equal(b.session.frame.opponents.length, 1);
  a.act({ type: "new-game" });
  assert.equal(a.view.session.frame.opponents.length, 1);
});
