import { test } from "node:test";
import assert from "node:assert/strict";
import { changePlaytest, getPlaytest, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

function table() {
  const db = testDb(), deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring");
  let view = startPlaytest(db, OWNER, deck, { mode: "practice" });
  const act = (action: PlaytestAction) => {
    view = changePlaytest(db, OWNER, deck, { session_id: view.session.id, expected_version: view.session.version, action });
    return view;
  };
  act({ type: "keep" });
  return { db, deck, act, get view(): PlaytestView { return view; } };
}

/** Rewrites the stored payload the way an older build (or a bad merge) left it. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function store(t: ReturnType<typeof table>, edit: (stored: any) => void) {
  const stored = JSON.parse(JSON.stringify(t.view.session));
  edit(stored);
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(JSON.stringify(stored), t.deck);
}

test("a session saved before engine-shaped fields parses with defaults and canonical counters", () => {
  const t = table();
  const id = t.view.session.frame.zones.hand[0];
  t.act({ type: "draw", count: 1 });
  t.act({ type: "undo" }); // a populated future
  store(t, (stored) => {
    // The first format-1 sessions had no player state or engine-shaped fields,
    // and stored counters under whatever name was typed.
    for (const f of [stored.frame, ...stored.past, ...stored.future]) {
      delete f.player;
      for (const o of Object.values(f.objects) as Record<string, unknown>[])
        for (const key of ["owner", "controller", "face_down", "summoning_sick"]) delete o[key];
    }
    stored.frame.objects[id].counters = { "+1/+1": 2, "−1/−1": 1, Charge: 3, Doom: 1, constructor: 2 };
  });
  const read = getPlaytest(t.db, OWNER, t.deck)!.session;
  assert.deepEqual(read.frame.player, { counters: {}, monarch: false, initiative: false, top_revealed: false });
  // Every frame gets its own player and counter map.
  const frames = [read.frame, ...read.past, ...read.future];
  assert.equal(new Set(frames.map((f) => f.player)).size, frames.length);
  assert.equal(new Set(frames.map((f) => f.player.counters)).size, frames.length);
  const obj = read.frame.objects[id];
  assert.deepEqual([obj.owner, obj.controller, obj.face_down, obj.summoning_sick], [0, 0, false, false]);
  assert.deepEqual({ ...obj.counters }, { p1p1: 2, m1m1: 1, charge: 3, Doom: 1, constructor: 2 });
  assert.ok(read.cards["id-atraxa"].image_normal !== undefined, "card images survive parsing");
  // The migrated session keeps working, and undo frames stay independent.
  t.act({ type: "player-counter", name: "energy", delta: 1 });
  t.act({ type: "undo" });
  t.act({ type: "redo" });
  assert.deepEqual(t.view.session.frame.player.counters, { energy: 1 });
  assert.deepEqual(t.view.session.past.at(-1)!.player.counters, {});
});

test("merged counter names that would overflow fail into the explicit restart path", () => {
  const t = table();
  t.act({ type: "draw", count: 1 });
  t.act({ type: "undo" });
  store(t, (stored) => {
    const f = stored.future[0], id = f.zones.hand[0];
    f.objects[id].counters = { Charge: 1000000, charge: 1 };
  });
  assert.throws(() => getPlaytest(t.db, OWNER, t.deck), /start a new session/);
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
  t.act({ type: "move", ids: [commander], zone: "stack" }); // cast
  assert.equal(casts(), 1);
  t.act({ type: "move", ids: [commander], zone: "battlefield" }); // resolve
  assert.equal(casts(), 1);
  t.act({ type: "move", ids: [commander], zone: "command" });
  t.act({ type: "move", ids: [commander], zone: "battlefield" }); // put
  assert.equal(casts(), 1);
  t.act({ type: "move", ids: [commander], zone: "command" });
  t.act({ type: "move", ids: [commander], zone: "battlefield", cast: true }); // cast without the stack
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
  store(t, (stored) => {
    delete stored.log;
    for (const f of [stored.frame, ...stored.past, ...stored.future]) {
      delete f.step;
      delete f.day_night;
      delete f.player.top_revealed;
    }
  });
  const read = getPlaytest(t.db, OWNER, t.deck)!.session;
  const frames = [read.frame, ...read.past, ...read.future];
  assert.ok(read.past.length > 0 && read.future.length === 1);
  assert.deepEqual(read.log, []);
  for (const f of frames) assert.deepEqual([f.step, f.day_night, f.player.top_revealed], [0, "neither", false]);
  assert.equal(new Set(frames.map((f) => f.player)).size, frames.length);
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
  t.act({ type: "arrange-top", top: [c, a], bottom: [d], hand: [b], graveyard: [e], exile: [] });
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
  assert.throws(() => t.act({ type: "arrange-top", top: [a, a], bottom: [], hand: [], graveyard: [], exile: [] }), /once/);
  assert.throws(() => t.act({ type: "arrange-top", top: [b], bottom: [], hand: [], graveyard: [], exile: [] }), /look again/);
});

test("face-down permanents: battlefield only, logged privately, revealed as they leave", () => {
  const t = table();
  const [a, b] = ids(t).hand;
  assert.throws(() => t.act({ type: "face-down", ids: [a], face_down: true }), /battlefield/);
  t.act({ type: "move", ids: [a, b], zone: "battlefield" });
  t.act({ type: "face-down", ids: [a, b], face_down: true });
  const f = t.view.session.frame;
  assert.deepEqual([f.objects[a].face_down, f.objects[b].face_down], [true, true]);
  t.act({ type: "counter", id: a, name: "+1/+1", delta: 1 });
  t.act({ type: "face-down", ids: [b], face_down: false });
  t.act({ type: "move", ids: [a], zone: "graveyard" });
  assert.equal(t.view.session.frame.objects[a].face_down, false);
  const log = shown(t).slice(-4);
  assert.deepEqual(log.map((e) => [e.kind, e.private ?? false]), [["face-down", true], ["counter", true], ["face-up", false], ["move", false]]);
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.objects[a].face_down, true);
});

test("the log names lands played and spells cast, turn by turn, and undo keeps it consistent", () => {
  const db = testDb(), deck = newDeck(db);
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
  act({ type: "move", ids: [forest], zone: "battlefield" });
  act({ type: "move", ids: [ring], zone: "battlefield" });
  act({ type: "next-turn" });
  const commander = view.session.frame.zones.command[0];
  act({ type: "move", ids: [commander], zone: "stack", cast: true });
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
