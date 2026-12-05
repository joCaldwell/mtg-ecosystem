import { test } from "node:test";
import assert from "node:assert/strict";
import { predict } from "../src/playtest/change.ts";
import { changePlaytest, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

/** What the browser holds: the JSON the server sent, without the save time. */
const wire = (v: PlaytestView) => {
  const copy = JSON.parse(JSON.stringify(v));
  delete copy.session.updated_at;
  return copy;
};

test("the browser's prediction is the table the server saves, and never touches the held table", () => {
  const db = testDb(), deck = newDeck(db);
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring");
  let view = startPlaytest(db, OWNER, deck, { mode: "practice" });
  const hand = () => view.session.frame.zones.hand;
  const steps: ((v: PlaytestView) => PlaytestAction)[] = [
    () => ({ type: "keep" }),
    () => ({ type: "move", ids: [hand()[0]!], zone: "battlefield", row: "lands", intent: "land" }),
    () => ({ type: "move", ids: [hand()[1]!, hand()[0]!], zone: "hand", index: 0 }),
    (v) => ({ type: "tap", ids: v.session.frame.zones.battlefield, tapped: true }),
    (v) => ({ type: "move", ids: v.session.frame.zones.battlefield, zone: "graveyard" }),
    () => ({ type: "undo" }),
    () => ({ type: "redo" }),
    () => ({ type: "draw", count: 2 }),
    (v) => ({ type: "counter", ids: [v.session.frame.zones.command[0]!], name: "+1/+1", delta: 2 }),
    () => ({ type: "opponents", count: 0 }),
    () => ({ type: "opponents", count: 2 }),
    () => ({ type: "next-turn" }),
  ];
  for (const step of steps) {
    const held = wire(view), action = step(held), snapshot = JSON.stringify(held);
    const predicted = predict(held, action);
    assert.ok(predicted, `${action.type} is predicted`);
    view = changePlaytest(db, OWNER, deck, { session_id: view.session.id, expected_version: view.session.version, action });
    assert.deepEqual(wire(predicted), wire(view), `${action.type} predicts the saved table`);
    assert.equal(JSON.stringify(held), snapshot, "the held table is unchanged");
  }
  // Chance, server data and refusals wait for the server.
  const held = wire(view);
  const before = JSON.stringify(held);
  for (const action of [
    { type: "shuffle" },
    { type: "new-game" },
    { type: "token", oracle_id: "id-solring" },
    { type: "token", copy_id: held.session.frame.zones.command[0] },
    { type: "move", ids: ["no-such-card"], zone: "graveyard" },
    { type: "move", ids: [], zone: "graveyard" },
  ] as PlaytestAction[])
    assert.equal(predict(held, action), null, `${action.type} is not predicted`);
  assert.equal(JSON.stringify(held), before);
});
