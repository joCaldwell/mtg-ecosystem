import { test } from "node:test";
import assert from "node:assert/strict";
import type { PlaytestAction, PlaytestView, TableCard, TableObject } from "../web/src/api/client.ts";
import { playtestActions } from "../web/src/features/playtest/playAdapter.ts";
import { buildModel, cardMaker, liveStats } from "../web/src/features/playtest/playModel.ts";

// Placeholder cards: the adapter reads only type lines and face counts.
const cards: Record<string, TableCard> = {
  creature: { oracle_id: "creature", name: "Test Creature", type_line: "Creature — Test", faces: [] },
  walker: { oracle_id: "walker", name: "Test Walker", type_line: "Legendary Planeswalker — Test", faces: [] },
  aura: { oracle_id: "aura", name: "Test Aura", type_line: "Enchantment — Aura", faces: [] },
  twoFaced: { oracle_id: "twoFaced", name: "Front // Back", faces: [{ name: "Front", type_line: "Creature" }, { name: "Back", type_line: "Creature" }] },
};

function object(id: string, oracle_id: string, extra: Partial<TableObject> = {}): TableObject {
  return { id, oracle_id, token: false, role: "card", owner: 0, controller: 0, tapped: false, face: 0, face_down: false, summoning_sick: false,
    row: "creatures", counters: {}, power: null, toughness: null, attached_to: null, cast_count: 0, ...extra };
}

function table(objects: TableObject[], zones: Partial<PlaytestView["session"]["frame"]["zones"]>): PlaytestView {
  const empty = { library: [], hand: [], battlefield: [], command: [], companion: [], graveyard: [], exile: [], stack: [] };
  return {
    session: {
      format: 1, id: "session", deck_id: 1, deck_name: "Deck", deck_revision: 1, version: 1, updated_at: "", cards,
      frame: {
        objects: Object.fromEntries(objects.map((o) => [o.id, o])), zones: { ...empty, ...zones }, life: 40,
        player: { counters: {}, monarch: false, initiative: false }, turn: 1,
        opening: { stage: "playing", mode: "commander", mulligans: 0, bottom: [] },
      },
      past: [], future: [], ui: { selected: [], pinned: null, viewer: null, draft: { text: "", oracle_id: null, request_id: "r" } },
    },
    computed: { counts: {} as never, bottom_required: 0, can_keep: false, can_mulligan: false, can_undo: false, can_redo: false },
  } as PlaytestView;
}

function recorder(view: PlaytestView) {
  const sent: PlaytestAction[] = [];
  const play = playtestActions(view, (action) => {
    const resolved = typeof action === "function" ? action(view) : action;
    if (resolved) sent.push(resolved);
  }, () => {});
  return { play, sent };
}
const options = { playing: true, drawn: [], bottomRequired: 0 };

test("an attachment chain renders every link under its host", () => {
  // A is attached to B, and B to C.
  const view = table([
    object("C", "creature"),
    object("B", "aura", { row: "permanents", attached_to: "C" }),
    object("A", "aura", { row: "permanents", attached_to: "B" }),
  ], { battlefield: ["C", "B", "A"] });
  const model = buildModel(view, options);
  const shown = model.battlefield.flat().flatMap((lane) => lane.cards);
  assert.deepEqual(shown.map((c) => c.id), ["C"]);
  assert.equal(shown[0].attachments?.[0].id, "B");
  assert.equal(shown[0].attachments?.[0].attachments?.[0].id, "A");
  // Each link keeps its own menu, with Detach.
  const { play } = recorder(view);
  const menu = play.adapter.menu({ id: "A", ids: ["A"], group: ["A"], zone: "battlefield" });
  assert.ok(menu.some((item) => item.id === "detach"));
});

test("grouping keys are structured, so free-text counter names cannot collide", () => {
  const view = table([
    object("x", "creature", { counters: { "a=1|b": 2 } }),
    object("y", "creature", { counters: { a: 1, b: 2 } }),
    object("z", "creature", { face_down: true }),
    object("w", "creature"),
  ], { battlefield: ["x", "y", "z", "w"] });
  const card = cardMaker(view, options);
  const keys = ["x", "y", "z", "w"].map((id) => card(id).stackKey);
  assert.equal(new Set(keys).size, 4);
});

test("dragging a mixed selection onto the hand reorders only the hand cards", () => {
  const view = table([object("h1", "creature"), object("h2", "creature"), object("f1", "creature")], { hand: ["h1", "h2"], battlefield: ["f1"] });
  const { play, sent } = recorder(view);
  play.adapter.move(["h2", "f1"], { zone: "hand", before: "h1" });
  assert.deepEqual(sent, [{ type: "move", ids: ["h2"], zone: "hand", row: undefined, index: 0, cast: undefined }]);
});

test("F, X and +/- over a selection are one batch each, with a counter kind per target", () => {
  const view = table([
    object("w", "walker", { row: "permanents" }),
    object("c", "creature"),
    object("d", "twoFaced"),
    object("e", "twoFaced", { face: 1 }),
  ], { battlefield: ["w", "c", "d", "e"] });
  const { play, sent } = recorder(view);
  play.flip(["d", "e", "c"]);
  play.tokenCopy(["w", "c"]);
  play.stepCounter(["w", "c"], 1);
  assert.deepEqual(sent, [
    { type: "batch", actions: [{ type: "edit", id: "d", face: 1 }, { type: "edit", id: "e", face: 0 }] },
    { type: "batch", actions: [{ type: "token", copy_id: "w" }, { type: "token", copy_id: "c" }] },
    { type: "batch", actions: [{ type: "counter", ids: ["w"], name: "loyalty", delta: 1 }, { type: "counter", ids: ["c"], name: "p1p1", delta: 1 }] },
  ]);
});

test("drop targets need adapter approval: hand only before keep, companion only when the deck has one", () => {
  const view = table([object("h1", "creature"), object("h2", "creature")], { hand: ["h1", "h2"] });
  view.session.frame.opening.stage = "choosing" as never;
  const opening = recorder(view).play.adapter;
  assert.equal(opening.canDrop!(["h1"], { zone: "battlefield", before: null }), false);
  assert.equal(opening.canDrop!(["h2"], { zone: "hand", before: "h1" }), true);
  const playing = recorder(table([object("h1", "creature")], { hand: ["h1"] })).play.adapter;
  assert.equal(playing.canDrop!(["h1"], { zone: "companion", before: null }), false);
  const companion = table([object("h1", "creature"), object("k", "creature", { role: "companion" })], { hand: ["h1"], companion: ["k"] });
  assert.equal(recorder(companion).play.adapter.canDrop!(["h1"], { zone: "companion", before: null }), true);
});

test("live power/toughness follows +1/+1 and -1/-1 counters and set values", () => {
  const birds = { power: "0", toughness: "1" };
  assert.equal(liveStats(birds, object("a", "creature")), null);
  assert.equal(liveStats(birds, object("a", "creature", { counters: { p1p1: 2 } })), "2/3");
  assert.equal(liveStats(birds, object("a", "creature", { counters: { p1p1: 1, m1m1: 1 } })), null);
  assert.equal(liveStats(birds, object("a", "creature", { counters: { p1p1: 2 }, toughness: "5" })), "2/5");
  assert.equal(liveStats({ power: "*", toughness: "*" }, object("a", "creature", { counters: { p1p1: 1 } })), null);
  assert.equal(liveStats({ power: "*", toughness: "*" }, object("a", "creature", { power: "4", toughness: "4" })), "4/4");
  assert.equal(liveStats({}, object("a", "creature", { counters: { p1p1: 1 } })), null);
});
