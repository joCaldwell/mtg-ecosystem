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
  assert.deepEqual(read.frame.player, { counters: {}, monarch: false, initiative: false });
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
