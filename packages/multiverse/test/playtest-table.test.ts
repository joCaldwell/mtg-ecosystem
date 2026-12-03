import { test } from "node:test";
import assert from "node:assert/strict";
import type { PlaytestAction, PlaytestView, TableCard, TableObject } from "../web/src/api/client.ts";
import { playtestActions } from "../web/src/features/playtest/playAdapter.ts";
import { buildModel, cardMaker, liveStats } from "../web/src/features/playtest/playModel.ts";
import { logTurns, turnStats } from "../web/src/features/playtest/playLog.ts";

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
        player: { counters: {}, monarch: false, initiative: false, top_revealed: false }, turn: 1, step: 0, day_night: "neither",
        opening: { stage: "playing", mode: "commander", mulligans: 0, bottom: [] },
      },
      past: [], future: [], log: [], ui: { selected: [], pinned: null, viewer: null, draft: { text: "", oracle_id: null, request_id: "r" } },
    },
    computed: { counts: {} as never, bottom_required: 0, can_keep: false, can_mulligan: false, can_undo: false, can_redo: false },
  } as PlaytestView;
}

function recorder(view: PlaytestView) {
  const sent: PlaytestAction[] = [], opened: string[] = [];
  const play = playtestActions(view, (action) => {
    const resolved = typeof action === "function" ? action(view) : action;
    if (resolved) sent.push(resolved);
  }, {
    openViewer: (zone, search) => opened.push(search ? `${zone} search` : zone),
    askCount: (kind) => opened.push(`count ${kind}`),
  });
  return { play, sent, opened };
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

test("a face-down permanent is a nameless 2/2 that shows its real face only to you, and groups apart", () => {
  const view = table([object("down", "creature", { face_down: true, counters: { p1p1: 1 } }), object("up", "creature")],
    { battlefield: ["down", "up"] });
  const card = cardMaker(view, options);
  const down = card("down");
  assert.equal(down.faceDown, true);
  assert.equal(down.face.name, "Face-down creature");
  assert.equal(down.face.image, null);
  assert.equal(down.hiddenFace?.name, "Test Creature");
  assert.equal(down.otherFace, null);
  assert.notEqual(down.stackKey, card("up").stackKey);
  const { play, sent } = recorder(view);
  const menu = play.adapter.menu({ id: "down", ids: ["down"], group: ["down"], zone: "battlefield" });
  assert.ok(menu.some((item) => item.label === "Turn face up"));
  assert.ok(!menu.some((item) => item.id === "flip"));
  // A mixed selection turns face down; an all-face-down one turns up.
  play.faceDown(["down", "up"]);
  play.faceDown(["down"]);
  assert.deepEqual(sent, [{ type: "face-down", ids: ["down", "up"], face_down: true }, { type: "face-down", ids: ["down"], face_down: false }]);
});

test("the library pile menu offers its tools and shows the top card only when revealed", () => {
  const view = table([object("a", "creature"), object("b", "walker")], { library: ["a", "b"] });
  assert.equal(buildModel(view, options).piles.find((p) => p.id === "library")?.top ?? null, null);
  assert.equal(buildModel(view, { ...options, revealTop: true }).piles.find((p) => p.id === "library")?.top?.id, "a");
  view.session.frame.player.top_revealed = true;
  assert.equal(buildModel(view, options).piles.find((p) => p.id === "library")?.top?.id, "a");
  const { play, sent, opened } = recorder(view);
  const items = play.adapter.pileMenu!("library");
  const pick = (id: string) => items.find((item) => item.id === id)!.onSelect!();
  assert.equal(items.find((item) => item.id === "top-revealed")?.label, "Stop revealing the top card");
  pick("mill"); pick("draw-bottom"); pick("reveal"); pick("top-revealed"); pick("look"); pick("search"); pick("mill-several");
  assert.deepEqual(sent, [
    { type: "mill", count: 1 }, { type: "draw", count: 1, bottom: true }, { type: "reveal" }, { type: "top-revealed", value: false },
  ]);
  assert.deepEqual(opened, ["library", "library search", "count mill"]);
  assert.deepEqual(play.adapter.pileMenu!("graveyard"), []);
});

test("day and night are exclusive player-panel toggles", () => {
  const view = table([], {});
  const model = buildModel(view, options);
  assert.deepEqual(model.player.designations.filter((d) => d.key === "day" || d.key === "night").map((d) => d.active), [false, false]);
  const { play, sent } = recorder(view);
  play.adapter.toggleDesignation!("day");
  view.session.frame.day_night = "day";
  play.adapter.toggleDesignation!("night");
  play.adapter.toggleDesignation!("day");
  assert.deepEqual(sent, [{ type: "day-night", value: "day" }, { type: "day-night", value: "night" }, { type: "day-night", value: "neither" }]);
});

test("the log reads by turn, hides undone steps and counts this turn against the game", () => {
  const view = table([], {});
  const s = view.session;
  s.frame.turn = 2;
  s.frame.step = 4;
  s.log = [
    { step: 1, turn: 0, seat: 0, kind: "keep", value: 7 },
    { step: 2, turn: 1, seat: 0, kind: "land", cards: ["creature"], count: 1, from: "hand", to: "battlefield" },
    { step: 3, turn: 2, seat: 0, kind: "draw", cards: ["walker"], count: 1, from: "library", to: "hand", private: true },
    { step: 4, turn: 2, seat: 0, kind: "cast", cards: ["walker"], count: 1, from: "hand", to: "battlefield" },
    // Undone: kept for redo, not shown.
    { step: 5, turn: 2, seat: 0, kind: "mill", cards: ["aura"], count: 1, from: "library", to: "graveyard" },
    // As another player sees a draw: no names.
    { step: 4, turn: 2, seat: 1, kind: "draw", count: 2, from: "library", to: "hand", private: true },
  ];
  assert.deepEqual(logTurns(s).map((t) => [t.label, t.lines.map((l) => l.text)]), [
    ["Opening hand", ["Kept 7"]],
    ["Turn 1", ["Played Test Creature"]],
    ["Turn 2", ["Drew Test Walker", "Cast Test Walker", "Drew 2 cards"]],
  ]);
  assert.deepEqual(turnStats(s), { turn: { drawn: 3, lands: 0, spells: 1 }, total: { drawn: 3, lands: 1, spells: 1 } });
});
