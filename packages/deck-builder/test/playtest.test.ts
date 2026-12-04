import { test } from "node:test";
import assert from "node:assert/strict";
import { changePlaytest, getPlaytest, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

function table(extra: string[] = []) {
  const db = testDb(), deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring");
  for (const oracle of extra) add(db, deck, oracle);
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

const reload = (t: ReturnType<typeof table>) => getPlaytest(t.db, OWNER, t.deck)!.session;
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
  // The original turning up or the copy moving leaves the copy nameless.
  t.act({ type: "face-down", ids: [land], face_down: false });
  t.act({ type: "move", ids: [token], zone: "graveyard" });
  assert.equal(copy().oracle_id, card.oracle_id);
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
  store(t, (stored) => { for (const f of [stored.frame, ...stored.past]) delete f.stats; });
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
  assert.deepEqual(shown(t).slice(-2).map((e) => [e.cards, e.private ?? false, e.labels]), [[[oracle(t, b)], false, undefined], [[oracle(t, c)], true, ["Face-down 1"]]]);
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
