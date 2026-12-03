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

test("a session saved before engine-shaped fields parses with defaults and canonical counters", () => {
  const t = table();
  const frame = t.view.session.frame, id = frame.zones.hand[0];
  const stored = JSON.parse(JSON.stringify(t.view.session));
  // The first format-1 sessions had no player state or engine-shaped fields,
  // and stored counters under whatever name was typed.
  for (const f of [stored.frame, ...stored.past]) {
    delete f.player;
    for (const o of Object.values(f.objects) as Record<string, unknown>[])
      for (const key of ["owner", "controller", "face_down", "summoning_sick"]) delete o[key];
  }
  stored.frame.objects[id].counters = { "+1/+1": 2, "−1/−1": 1, Charge: 3, Doom: 1 };
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(JSON.stringify(stored), t.deck);
  const read = getPlaytest(t.db, OWNER, t.deck)!.session;
  assert.deepEqual(read.frame.player, { counters: {}, monarch: false, initiative: false });
  const obj = read.frame.objects[id];
  assert.deepEqual([obj.owner, obj.controller, obj.face_down, obj.summoning_sick], [0, 0, false, false]);
  assert.deepEqual(obj.counters, { p1p1: 2, m1m1: 1, charge: 3, Doom: 1 });
  assert.ok(read.cards["id-atraxa"].image_normal !== undefined, "card images survive parsing");
});

test("an unreadable session asks for a new test instead of being misread", () => {
  const t = table();
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(JSON.stringify({ format: 1, frame: {} }), t.deck);
  assert.throws(() => getPlaytest(t.db, OWNER, t.deck), /start a new session/);
});

test("counters use canonical keys, proliferate adds one of each kind, player counters stay non-negative", () => {
  const t = table();
  const [a, b] = t.view.session.frame.zones.hand;
  t.act({ type: "move", ids: [a, b], zone: "battlefield" });
  t.act({ type: "counter", id: a, name: "+1/+1", delta: 2 });
  t.act({ type: "counter", ids: [a, b], name: "Charge", delta: 1 });
  t.act({ type: "player-counter", name: "energy", delta: 2 });
  t.act({ type: "player-counter", name: "poison", delta: -1 });
  t.act({ type: "proliferate", ids: [a], player: ["energy", "poison"] });
  const f = t.view.session.frame;
  assert.deepEqual(f.objects[a].counters, { p1p1: 3, charge: 2 });
  assert.deepEqual(f.objects[b].counters, { charge: 1 });
  assert.deepEqual(f.player.counters, { energy: 3 });
  t.act({ type: "designation", name: "monarch", value: true });
  assert.equal(t.view.session.frame.player.monarch, true);
  t.act({ type: "undo" });
  assert.equal(t.view.session.frame.player.monarch, false);
});

test("a commander leaving the command zone for the stack or battlefield counts a cast", () => {
  const t = table();
  const commander = t.view.session.frame.zones.command[0];
  t.act({ type: "move", ids: [commander], zone: "stack" });
  t.act({ type: "move", ids: [commander], zone: "battlefield" });
  assert.equal(t.view.session.frame.objects[commander].cast_count, 1);
  t.act({ type: "move", ids: [commander], zone: "command" });
  t.act({ type: "move", ids: [commander], zone: "battlefield" });
  assert.equal(t.view.session.frame.objects[commander].cast_count, 2);
});
