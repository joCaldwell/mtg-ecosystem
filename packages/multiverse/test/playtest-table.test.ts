import { test } from "node:test";
import assert from "node:assert/strict";
import type { PlaytestAction, PlaytestView, TableCard, TableObject } from "../web/src/api/client.ts";
import { playtestActions } from "../web/src/features/playtest/playAdapter.ts";
import { buildModel, cardMaker, liveStats, publicNames, type ModelOptions } from "../web/src/features/playtest/playModel.ts";
import { describe, lineText, logRuns, logTurns, openingSummary, publicEntry, type LogEntry } from "../web/src/features/playtest/playLog.ts";
import { drawOffer } from "../web/src/features/playtest/drawOffer.ts";
import { DEFAULT_TOGGLES, decodeToggles, nextTurn, stepBack, stepForward, stepTo } from "../web/src/features/playtest/phaseTrack.ts";
import { bandSeats } from "../../game-ui/src/play-model.ts";
import { fitCards } from "../../game-ui/src/play-fit.ts";

// Placeholder cards: the adapter reads only type lines and face counts.
const cards: Record<string, TableCard> = {
  creature: { oracle_id: "creature", name: "Test Creature", type_line: "Creature — Test", faces: [] },
  walker: { oracle_id: "walker", name: "Test Walker", type_line: "Legendary Planeswalker — Test", faces: [] },
  aura: { oracle_id: "aura", name: "Test Aura", type_line: "Enchantment — Aura", faces: [] },
  twoFaced: { oracle_id: "twoFaced", name: "Front // Back", faces: [{ name: "Front", type_line: "Creature" }, { name: "Back", type_line: "Creature" }] },
  instant: { oracle_id: "instant", name: "Test Instant", type_line: "Instant", faces: [] },
  sorcery: { oracle_id: "sorcery", name: "Test Sorcery", type_line: "Sorcery", faces: [] },
  land: { oracle_id: "land", name: "Test Land", type_line: "Land", faces: [] },
};

function object(id: string, oracle_id: string, extra: Partial<TableObject> = {}): TableObject {
  return { id, oracle_id, token: false, role: "card", owner: 0, controller: 0, tapped: false, face: 0, face_down: false, summoning_sick: false,
    row: "creatures", counters: {}, power: null, toughness: null, attached_to: null, cast_count: 0, attacking: null, control: [], ...extra };
}

type Frame = PlaytestView["session"]["frame"];
const opponent = (seat: number, extra: Partial<Frame["opponents"][number]> = {}): Frame["opponents"][number] =>
  ({ name: `Opponent ${seat}`, life: 40, counters: {}, monarch: false, initiative: false, commander_damage: {}, defeated_turn: null,
    deck: null, opening: null, top_revealed: false, ...extra });

function table(objects: TableObject[], zones: Partial<Frame["zones"]>, opponents: Frame["opponents"] = []): PlaytestView {
  const empty = { library: [], hand: [], battlefield: [], command: [], companion: [], graveyard: [], exile: [], stack: [] };
  return {
    session: {
      format: 1, id: "session", deck_id: 1, deck_name: "Deck", deck_revision: 1, version: 1, updated_at: "", cards,
      frame: {
        objects: Object.fromEntries(objects.map((o) => [o.id, o])), zones: { ...empty, ...zones }, life: 40,
        player: { counters: {}, monarch: false, initiative: false, top_revealed: false, commander_damage: {} }, turn: 1, step: 0, day_night: "neither",
        revealed: null, stats: { drawn: 0, lands: 0, spells: 0, since_turn: null },
        opening: { stage: "playing", mode: "commander", mulligans: 0, bottom: [] }, opponents, active: 0, phase: "main", fired: { untap: false, draw: false },
      },
      past: [], future: [], log: [], ui: { selected: [], pinned: null, viewer: null, draft: { text: "", oracle_id: null, request_id: "r" } },
    },
    computed: { counts: {} as never, bottom_required: 0, can_keep: false, can_mulligan: false, can_undo: false, can_redo: false, seats: [] },
  } as PlaytestView;
}

function recorder(view: PlaytestView, shown = 0, side = 0) {
  const sent: PlaytestAction[] = [], opened: string[] = [];
  const play = playtestActions(view, (action) => {
    const resolved = typeof action === "function" ? action(view) : action;
    if (resolved) sent.push(resolved);
  }, {
    openViewer: (zone, search) => opened.push(search ? `${zone} search` : zone),
    openLibrary: () => opened.push("library panel"),
    openToken: (seat) => opened.push(`token ${seat}`),
    askAttack: (ids, seat) => opened.push(`attack ${seat}: ${ids.join(" ")}`),
    chooseDeck: (seat) => opened.push(`deck ${seat}`),
  }, shown, side);
  return { play, sent, opened };
}
const options: ModelOptions = { playing: true, drawn: [], bottomRequired: 0 };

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

test("tapping a copy keeps it in its stack", () => {
  const view = table([object("t1", "land", { tapped: true }), object("t2", "land"), object("t3", "land", { tapped: true })],
    { battlefield: ["t1", "t2", "t3"] });
  const card = cardMaker(view, options);
  assert.equal(new Set(["t1", "t2", "t3"].map((id) => card(id).stackKey)).size, 1);
});

test("Generic is a preset counter kind beside +1/+1, -1/-1 and Loyalty", () => {
  const view = table([object("c", "creature")], { battlefield: ["c"] });
  const { play, sent } = recorder(view);
  const kinds = play.adapter.counterKinds!("c");
  assert.deepEqual(kinds.map((kind) => kind.key), ["p1p1", "m1m1", "loyalty", "generic"]);
  assert.equal(kinds[3]!.short, "Generic");
  assert.ok(!play.adapter.otherCounters!.some((kind) => kind.key === "generic"));
  play.adapter.adjustCounter!(["c"], "generic", 1);
  assert.deepEqual(sent, [{ type: "counter", ids: ["c"], name: "generic", delta: 1 }]);
});

test("dragging a mixed selection onto the hand reorders only the hand cards", () => {
  const view = table([object("h1", "creature"), object("h2", "creature"), object("f1", "creature")], { hand: ["h1", "h2"], battlefield: ["f1"] });
  const { play, sent } = recorder(view);
  play.adapter.move(["h2", "f1"], { zone: "hand", before: "h1" });
  assert.deepEqual(sent, [{ type: "move", ids: ["h2"], zone: "hand", index: 0 }]);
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

test("a face-down permanent is a numbered 2/2 that shows its real face only to you and never groups", () => {
  const view = table([
    object("down", "twoFaced", { face_down: true, counters: { p1p1: 1 } }),
    object("down2", "walker", { face_down: true }),
    object("up", "creature"),
    object("aura", "aura", { row: "permanents", attached_to: "down" }),
  ], { battlefield: ["down", "down2", "up", "aura"] });
  const card = cardMaker(view, options);
  const down = card("down");
  assert.equal(down.faceDown, true);
  // Each face-down permanent has its own public label (CR 708.6), never its name.
  assert.equal(down.face.name, "Face-down 1");
  assert.equal(card("down2").face.name, "Face-down 2");
  assert.equal(down.face.image, null);
  assert.equal(down.hiddenFace?.name, "Front");
  assert.equal(down.otherFace, null);
  assert.equal(down.stackKey, null);
  assert.equal(card("down2").stackKey, null);
  assert.deepEqual(card("aura").facts, ["Attached to Face-down 1"]);
  assert.ok(!JSON.stringify(down.facts).includes("Front"));
  // Proliferate and other public lists use the same labels.
  const name = publicNames(view);
  assert.deepEqual(["down", "down2", "up"].map(name), ["Face-down 1", "Face-down 2", "Test Creature"]);
  // A face-down permanent is a 2/2 creature: creature row stays, + adds +1/+1 (not loyalty).
  const { play, sent } = recorder(view);
  const menu = play.adapter.menu({ id: "down", ids: ["down"], group: ["down"], zone: "battlefield" });
  assert.ok(menu.some((item) => item.label === "Turn face up"));
  assert.ok(!menu.some((item) => item.id === "flip"));
  const auraMenu = play.adapter.menu({ id: "aura", ids: ["aura"], group: ["aura"], zone: "battlefield" });
  const hosts = auraMenu.find((item) => item.id === "attach")!.items!.map((item) => item.label);
  assert.deepEqual(hosts, ["Face-down 1", "Face-down 2", "Test Creature"]);
  play.stepCounter(["down2"], 1);
  // F keeps the menu's guard: a face-down two-faced card does not turn.
  play.flip(["down"]);
  // A mixed selection turns face down; an all-face-down one turns up.
  play.faceDown(["down", "up"]);
  play.faceDown(["down"]);
  assert.deepEqual(sent, [
    { type: "counter", ids: ["down2"], name: "p1p1", delta: 1 },
    { type: "face-down", ids: ["down", "up"], face_down: true }, { type: "face-down", ids: ["down"], face_down: false },
  ]);
});

test("double-click and Play/Cast carry the intent: lands are played, spells go to the stack and resolve to the graveyard", () => {
  const view = table([
    object("l", "land"), object("i", "instant"), object("c", "creature"), object("s", "sorcery"),
    object("si", "instant"), object("sc", "creature"), object("cmd", "creature", { role: "commander" }),
  ], { hand: ["l", "i", "c", "s"], stack: ["si", "sc"], command: ["cmd"] });
  const { play, sent } = recorder(view);
  const double = (id: string, zone: Parameters<typeof play.adapter.activate>[1]) => play.adapter.activate(id, zone, "double", false);
  double("l", "hand");
  double("i", "hand");
  double("c", "hand");
  double("si", "stack");
  double("sc", "stack");
  double("cmd", "command");
  assert.deepEqual(sent.splice(0), [
    { type: "move", ids: ["l"], zone: "battlefield", intent: "land" },
    { type: "move", ids: ["i"], zone: "stack", intent: "cast" },
    { type: "move", ids: ["c"], zone: "battlefield", intent: "cast" },
    { type: "move", ids: ["si"], zone: "graveyard", intent: "resolve" },
    { type: "move", ids: ["sc"], zone: "battlefield", intent: "resolve" },
    { type: "move", ids: ["cmd"], zone: "battlefield", intent: "cast" },
  ]);
  // A mixed selection is one undo step: a batch of moves, each by its own route.
  const items = play.adapter.menu({ id: "l", ids: ["l", "i", "c", "s"], group: ["l"], zone: "hand" });
  items.find((item) => item.id === "cast")!.onSelect!();
  // Only an explicit Put places a card without casting it.
  items.find((item) => item.id === "put")!.onSelect!();
  assert.deepEqual(sent.splice(0), [
    { type: "batch", actions: [
      { type: "move", ids: ["l"], zone: "battlefield", intent: "land" },
      { type: "move", ids: ["i", "s"], zone: "stack", intent: "cast" },
      { type: "move", ids: ["c"], zone: "battlefield", intent: "cast" },
    ] },
    { type: "move", ids: ["l", "i", "c", "s"], zone: "battlefield", index: undefined, row: undefined },
  ]);
  // Drags: a land or permanent from the hand is played or cast; an instant
  // dragged to the battlefield is only put there; off the stack it resolves.
  play.adapter.move(["l", "c", "i"], { zone: "battlefield", before: null, lane: "lands" });
  play.adapter.move(["si"], { zone: "graveyard", before: null });
  play.adapter.move(["c"], { zone: "stack", before: null });
  assert.deepEqual(sent.splice(0), [
    { type: "batch", actions: [
      { type: "move", ids: ["l"], zone: "battlefield", row: "lands", intent: "land" },
      { type: "move", ids: ["i"], zone: "battlefield", row: "lands" },
      { type: "move", ids: ["c"], zone: "battlefield", row: "lands", intent: "cast" },
    ] },
    { type: "move", ids: ["si"], zone: "graveyard", intent: "resolve" },
    { type: "move", ids: ["c"], zone: "stack", intent: "cast" },
  ]);
});

test("the library opens its panel; its top shows only when revealed, and never during a look", () => {
  const view = table([object("a", "creature"), object("b", "walker")], { library: ["a", "b"] });
  const library = (o = options) => buildModel(view, o).piles.find((p) => p.id === "library")!;
  assert.equal(library().top ?? null, null);
  // A one-off reveal is the frame's, bound to the card it showed.
  view.session.frame.revealed = "a";
  assert.equal(library().top?.id, "a");
  assert.equal(library().revealed, true);
  view.session.frame.revealed = "b";
  assert.equal(library().top ?? null, null);
  view.session.frame.revealed = null;
  view.session.frame.player.top_revealed = true;
  assert.equal(library().top?.id, "a");
  assert.equal(library({ ...options, looking: true }).top ?? null, null);
  assert.equal(library({ ...options, looking: true }).revealed, false);
  const { play, sent, opened } = recorder(view);
  // One panel replaces the pile's menu: a right-click opens it like a click.
  assert.equal(play.adapter.pileMenu, undefined);
  const items = play.libraryActions();
  const pick = (id: string) => items.find((item) => item.id === id)!.onSelect();
  assert.deepEqual(items.map((item) => item.id), ["search", "shuffle", "draw-bottom", "reveal", "top-revealed"]);
  assert.equal(items.find((item) => item.id === "top-revealed")?.checked, true);
  pick("shuffle"); pick("draw-bottom"); pick("reveal"); pick("top-revealed"); pick("search");
  play.adapter.openPile!("library");
  play.adapter.openPile!("graveyard");
  assert.deepEqual(sent, [
    { type: "shuffle" }, { type: "draw", count: 1, bottom: true }, { type: "reveal" }, { type: "top-revealed", value: false },
  ]);
  assert.deepEqual(opened, ["library search", "library panel", "graveyard"]);
});

test("day and night are the game's, set from the header, not player toggles", () => {
  const view = table([], {});
  const model = buildModel(view, options);
  assert.ok(!model.player.designations.some((d) => d.key === "day" || d.key === "night"));
  const { play, sent } = recorder(view);
  play.setDayNight("day");
  view.session.frame.day_night = "day";
  play.setDayNight("day");
  play.setDayNight("night");
  play.setDayNight("neither");
  assert.deepEqual(sent, [{ type: "day-night", value: "day" }, { type: "day-night", value: "night" }, { type: "day-night", value: "neither" }]);
});

test("the log reads by turn with each turn's counts and hides undone steps", () => {
  const view = table([], {});
  const s = view.session;
  s.frame.turn = 2;
  s.frame.step = 4;
  s.log = [
    { step: 1, turn: 0, seat: 0, kind: "mulligan", value: 2, count: 6 },
    { step: 1, turn: 0, seat: 0, kind: "keep", value: 6, count: 1, private: true },
    { step: 2, turn: 1, seat: 0, kind: "land", cards: ["creature"], count: 1, from: "hand", to: "battlefield" },
    { step: 3, turn: 2, seat: 0, kind: "draw", cards: ["walker"], count: 1, from: "library", to: "hand", private: true },
    { step: 4, turn: 2, seat: 0, kind: "cast", cards: ["walker"], count: 1, from: "hand", to: "battlefield" },
    // Undone: kept for redo, not shown.
    { step: 5, turn: 2, seat: 0, kind: "mill", cards: ["aura"], count: 1, from: "library", to: "graveyard" },
    // As another player sees a draw: no names.
    { step: 4, turn: 2, seat: 1, kind: "draw", count: 2, from: "library", to: "hand", private: true },
  ];
  assert.deepEqual(logTurns(s).map((t) => [t.label, t.counts, t.lines.map((l) => l.text)]), [
    ["Opening hand", { drawn: 0, lands: 0, spells: 0 }, ["Mulliganed to 6", "Kept 6, bottomed a card"]],
    ["Turn 1", { drawn: 0, lands: 1, spells: 0 }, ["Played Test Creature"]],
    // A private draw reads as a count, even to its owner.
    ["Turn 2", { drawn: 3, lands: 0, spells: 1 }, ["Drew a card", "Cast Test Walker", "Opponent 1 drew 2 cards"]],
  ]);
});

test("a new game's log starts at the step its frame names, and undoing it shows the game before", () => {
  const s = table([], {}).session;
  s.log = [
    { step: 1, turn: 0, seat: 0, kind: "keep", value: 7 },
    { step: 2, turn: 1, seat: 0, kind: "land", cards: ["land"], count: 1, from: "hand", to: "battlefield" },
    // Step 3 dealt a new game: it writes no entry.
    { step: 4, turn: 0, seat: 0, kind: "mulligan", value: 1, count: 7 },
  ];
  s.frame.turn = 0;
  s.frame.step = 4;
  s.frame.game = { step: 3, deck_revision: 2 };
  assert.deepEqual(logTurns(s).map((t) => [t.label, t.lines.map((l) => l.text)]), [
    ["Opening hand", ["Started a new game", "Mulliganed to 7"]],
  ]);
  // Undone to the first game: its frames start at step 0.
  s.frame.step = 2;
  s.frame.turn = 1;
  s.frame.game = { step: 0, deck_revision: 1 };
  assert.deepEqual(logTurns(s).map((t) => [t.label, t.lines.map((l) => l.text)]), [
    ["Opening hand", ["Kept 7"]],
    ["Turn 1", ["Played Test Land"]],
  ]);
});

test("log runs merge single draws and name each other player once, for display only", () => {
  const s = table([], {}, [opponent(1, { name: "Bob" }), opponent(2, { name: "Bob Smith" })]).session;
  s.frame.turn = 1;
  s.frame.step = 9;
  s.log = [
    { step: 1, turn: 0, seat: 0, kind: "mulligan", value: 1, count: 7 },
    { step: 2, turn: 0, seat: 0, kind: "keep", value: 6, count: 1, private: true },
    { step: 3, turn: 1, seat: 0, kind: "draw", count: 1, from: "library", to: "hand", private: true },
    { step: 4, turn: 1, seat: 0, kind: "draw", count: 1, from: "library", to: "hand", private: true },
    { step: 5, turn: 1, seat: 0, kind: "draw", count: 2, from: "library", to: "hand", private: true },
    { step: 6, turn: 1, seat: 1, kind: "draw", count: 1, from: "library", to: "hand", private: true },
    { step: 7, turn: 1, seat: 1, kind: "life", value: 37, delta: -3, target: 2 },
    { step: 8, turn: 1, seat: 1, kind: "land", cards: ["land"], count: 1, from: "hand", to: "battlefield" },
  ];
  const stored = structuredClone(s.log);
  const [opening, turn] = logTurns(s);
  assert.equal(openingSummary(opening!), "Kept 6 · 1 mulligan");
  assert.deepEqual(logRuns(s, turn!.lines).map((run) => [run.seat, run.lines.map((l) => l.text)]), [
    [0, ["Drew 4 cards"]],
    // Bob's run drops his name, but not the start of Bob Smith's.
    [1, ["Drew a card", "Bob Smith lost 3 life (37)", "Played Test Land"]],
  ]);
  assert.deepEqual(s.log, stored);
});

test("log lines lead with a verb and state what actually happened", () => {
  const s = table([], {}).session;
  const line = (entry: Omit<LogEntry, "step" | "turn" | "seat">) => lineText(describe(s, { step: 1, turn: 1, seat: 0, ...entry } as LogEntry));
  // Several cards: one line, the count, then their names.
  assert.equal(line({ kind: "mill", cards: ["land", "instant"], count: 2, from: "library", to: "graveyard" }), "Milled 2: Test Land, Test Instant");
  assert.equal(line({ kind: "move", cards: ["land", "aura"], count: 2, from: "battlefield", to: "graveyard" }), "Put 2 cards into the graveyard from the battlefield: Test Land, Test Aura");
  // The server records the position a card actually took.
  assert.equal(line({ kind: "move", cards: ["aura"], count: 1, from: "hand", to: "library", position: 3 }), "Put Test Aura 3rd from the top of the library from your hand");
  assert.equal(line({ kind: "move", cards: ["aura"], count: 1, from: "hand", to: "library", position: "bottom" }), "Put Test Aura on the bottom of the library from your hand");
  assert.equal(line({ kind: "move", cards: ["aura"], count: 1, from: "battlefield", to: "exile" }), "Exiled Test Aura from the battlefield");
  assert.equal(line({ kind: "draw", count: 1, from: "library", to: "hand", position: "bottom", private: true }), "Drew a card from the bottom");
  assert.equal(line({ kind: "counter", cards: ["walker"], count: 1, name: "loyalty", delta: -3 }), "Removed 3 loyalty counters from Test Walker");
  assert.equal(line({ kind: "counter", cards: ["creature"], count: 1, name: "p1p1", delta: 1 }), "Added 1 +1/+1 counter to Test Creature");
  assert.equal(line({ kind: "proliferate", count: 0, on: true }), "Proliferated you");
  assert.equal(line({ kind: "proliferate", cards: ["creature"], count: 1, on: false }), "Proliferated Test Creature");
  assert.equal(line({ kind: "resolve", cards: ["instant"], count: 1, from: "stack", to: "graveyard" }), "Resolved Test Instant into the graveyard");
  assert.equal(line({ kind: "life", value: 35, delta: -5 }), "Lost 5 life (35)");
  assert.equal(line({ kind: "keep", value: 7 }), "Kept 7");
});

test("the log is worded from its public view: face-down permanents are never named", () => {
  const s = table([], {}).session;
  const entry = (e: Omit<LogEntry, "step" | "turn" | "seat">) => ({ step: 1, turn: 1, seat: 0, ...e } as LogEntry);
  const down = entry({ kind: "face-down", cards: ["creature"], count: 1, private: true, labels: ["Face-down 1"] });
  assert.equal(publicEntry(down).cards, undefined);
  const parts = describe(s, down);
  assert.equal(lineText(parts), "Turned a card face down (Face-down 1)");
  assert.ok(parts.every((p) => typeof p === "string" && !p.includes("Test Creature")));
  // An older session logged turning a card down as public: still unnamed.
  assert.equal(lineText(describe(s, entry({ kind: "face-down", cards: ["creature"], count: 1 }))), "Turned a card face down");
  // What happens to it while face down uses its label too.
  assert.equal(lineText(describe(s, entry({ kind: "counter", cards: ["creature"], count: 1, name: "p1p1", delta: 1, private: true, labels: ["Face-down 1"] }))),
    "Added 1 +1/+1 counter to a card (Face-down 1)");
  // Turned face up, it is public and named, as a card the reader can point at.
  const up = describe(s, entry({ kind: "face-up", cards: ["creature"], count: 1 }));
  assert.equal(lineText(up), "Turned Test Creature face up");
  assert.deepEqual(up.filter((p) => typeof p !== "string"), [{ oracle: "creature", name: "Test Creature" }]);
});

test("a land dragged onto the stack is only put there, never cast", () => {
  const view = table([object("l", "land")], { hand: ["l"] });
  const { play, sent } = recorder(view);
  play.adapter.move(["l"], { zone: "stack", before: null });
  assert.deepEqual(sent, [{ type: "move", ids: ["l"], zone: "stack" }]);
});

test("a face-down permanent saved in another lane renders in the creature row", () => {
  const view = table([object("down", "land", { face_down: true, row: "lands" }), object("up", "land", { row: "lands" })], { battlefield: ["down", "up"] });
  const lanes = buildModel(view, options).battlefield.flat();
  const lane = (id: string) => lanes.find((l) => l.cards.some((c) => c.id === id))?.id;
  assert.deepEqual([lane("down"), lane("up")], ["creatures", "lands"]);
});

test("a nameless token copy is described by what everyone sees, never an empty chip", () => {
  const s = table([], {}).session;
  s.cards["copy"] = { oracle_id: "copy", name: "", type_line: "Creature", power: "2", toughness: "2", faces: [] } as TableCard;
  const entry = (e: Omit<LogEntry, "step" | "turn" | "seat">) => ({ step: 1, turn: 1, seat: 0, ...e } as LogEntry);
  const one = describe(s, entry({ kind: "token", cards: ["copy"], count: 1, to: "battlefield" }));
  assert.equal(lineText(one), "Created a nameless 2/2 creature");
  assert.ok(one.every((p) => typeof p === "string"), "no chip without a name");
  const two = describe(s, entry({ kind: "move", cards: ["copy", "creature"], count: 2, from: "battlefield", to: "graveyard" }));
  assert.equal(lineText(two), "Put 2 cards into the graveyard from the battlefield: a nameless 2/2 creature, Test Creature");
});

test("dragging permanents onto a seat marks them attacking it; the table judges no eligibility", () => {
  const view = table([
    object("bear", "creature"),
    object("tired", "creature", { tapped: true }),
    object("land", "land", { row: "lands" }),
    object("animated", "land", { row: "creatures" }),
    object("lent", "creature", { controller: 1 }),
  ], { battlefield: ["bear", "tired", "land", "animated", "lent"] }, [opponent(1), opponent(2), opponent(3, { defeated_turn: 4 })]);
  const { play, sent } = recorder(view);
  const at = (seat: number) => ({ zone: `opponent:${seat}` });
  assert.equal(play.adapter.canDrop!(["bear"], at(2)), true);
  // Which permanents may really attack is the engine's call: a land or a
  // tapped creature is marked as the player says.
  assert.equal(play.adapter.canDrop!(["animated"], at(2)), true);
  assert.equal(play.adapter.canDrop!(["land"], at(2)), true);
  assert.equal(play.adapter.canDrop!(["tired"], at(2)), true);
  assert.equal(play.adapter.canDrop!(["lent"], at(1)), false, "never its own controller");
  assert.equal(play.adapter.canDrop!(["bear"], { zone: "player" }), false);
  assert.equal(play.adapter.canDrop!(["bear"], at(3)), false, "a player marked out is out of the game");
  play.adapter.move(["bear", "animated"], at(2));
  assert.deepEqual(sent, [{ type: "attack", ids: ["bear", "animated"], defender: 2 }]);
  // The menu offers the same, by seat, without the defeated player.
  const menu = play.adapter.menu({ id: "bear", ids: ["bear"], group: ["bear"], zone: "battlefield" });
  const attack = menu.find((item) => item.id === "attack");
  assert.deepEqual(attack?.items?.map((item) => item.label), ["Opponent 1", "Opponent 2"]);
  // An opponent's permanent can be taken back; yours can be given away.
  assert.ok(play.adapter.menu({ id: "lent", ids: ["lent"], group: ["lent"], zone: "battlefield" }).some((item) => item.id === "take-control"));
  assert.deepEqual(menu.find((item) => item.id === "control")?.items?.map((item) => item.label), ["Opponent 1", "Opponent 2"]);
});

test("a dummy's board shows at full size, its creatures attack you or another dummy, and cards dropped on it are its", () => {
  const view = table([
    object("bear", "creature"),
    object("lent", "creature", { controller: 1, control: [1] }),
    object("wall", "creature", { controller: 1, control: [1], row: "permanents", tapped: true, attacking: 0, power: "2", toughness: "2" }),
    object("tired", "creature", { controller: 2, control: [2], tapped: true }),
    object("held", "creature"),
  ], { battlefield: ["bear", "lent", "wall", "tired"], hand: ["held"] }, [opponent(1), opponent(2), opponent(3, { defeated_turn: 2 })]);
  view.computed.combat = { life: 38, commander_damage: {}, opponents: [{ life: 40, commander_damage: {} }, { life: 40, commander_damage: {} }, { life: 40, commander_damage: {} }] };
  const model = buildModel(view, options);
  // The dummy's board in the viewer's three rows, by the same lane rule.
  assert.deepEqual(model.opponents![0].battlefield!.map((row) => row.flatMap((lane) => lane.cards.map((c) => c.id))), [["lent"], ["wall"], []]);
  assert.deepEqual([model.opponents![0].hint, model.player.id, model.player.hint], ["1", "player", "0"]);
  // An attack on you wears your colour, and your vitals preview it.
  assert.deepEqual(cardMaker(view, options)("wall").attack, { seat: "player", short: "→ You", label: "Attacking you", tone: 0 });
  assert.deepEqual([model.player.attackers, model.player.incoming], [1, { life: 38, damage: 2, commander: [] }]);
  const { play, sent } = recorder(view, 1);
  assert.equal(play.adapter.canDrop!(["lent"], { zone: "player" }), true);
  assert.equal(play.adapter.canDrop!(["lent"], { zone: "opponent:2" }), true);
  assert.equal(play.adapter.canDrop!(["tired"], { zone: "player" }), true, "tapped or not is the player's call");
  play.adapter.move(["lent"], { zone: "player" });
  const menu = play.adapter.menu({ id: "lent", ids: ["lent"], group: ["lent"], zone: "battlefield" });
  assert.deepEqual(menu.find((item) => item.id === "attack")?.items?.map((item) => item.label), ["You", "Opponent 2"]);
  assert.deepEqual(menu.find((item) => item.id === "control")?.items?.map((item) => item.label), ["Opponent 2"]);
  // With seat 1's board shown, a seat's attack-all sends seat 1's creatures.
  play.adapter.seatMenu!("player").find((item) => item.id === "attack-all")!.onSelect!();
  // On the shown board: your permanent comes under its control; a card from
  // your hand is put there (not cast) and comes under its control in one step.
  play.adapter.move(["bear"], { zone: "battlefield", lane: "creatures", seat: "opponent:1" });
  play.adapter.move(["held"], { zone: "battlefield", lane: "creatures", seat: "opponent:1" });
  // A mixed drop leaves nothing behind: one step puts the hand card there and
  // brings both under that board's control; on your own board the hand card
  // is cast and the other player's permanent comes back to you.
  play.adapter.move(["held", "bear"], { zone: "battlefield", lane: "creatures", seat: "opponent:1" });
  play.adapter.move(["held", "lent"], { zone: "battlefield", lane: "creatures" });
  // Each card on the field carries its own controller's seat.
  assert.deepEqual(["bear", "lent", "held"].map((id) => cardMaker(view, options)(id).seat), ["player", "opponent:1", undefined]);
  assert.equal(play.adapter.canDrop!(["held"], { zone: "battlefield", seat: "opponent:3" }), false, "a defeated seat takes nothing");
  assert.deepEqual(sent, [
    { type: "attack", ids: ["lent"], defender: 0 },
    { type: "attack", ids: ["lent"], defender: 0 },
    { type: "control", ids: ["bear"], seat: 1 },
    { type: "batch", actions: [{ type: "move", ids: ["held"], zone: "battlefield", row: "creatures" }, { type: "control", ids: ["held"], seat: 1 }] },
    { type: "batch", actions: [{ type: "move", ids: ["held"], zone: "battlefield", row: "creatures" }, { type: "control", ids: ["held", "bear"], seat: 1 }] },
    { type: "batch", actions: [{ type: "move", ids: ["held"], zone: "battlefield", row: "creatures", intent: "cast" }, { type: "control", ids: ["lent"], seat: 0 }] },
  ]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { step: 1, turn: 3, seat: 0, ...entry } as LogEntry));
  assert.equal(line({ kind: "attack", seat: 1, cards: ["creature"] }), "Opponent 1 attacked you with Test Creature");
  assert.equal(line({ kind: "attack", seat: 1, target: 2, cards: ["creature"] }), "Opponent 1 attacked Opponent 2 with Test Creature");
  assert.equal(line({ kind: "attack", seat: 1, on: false, cards: ["creature"] }), "Opponent 1 removed Test Creature from combat");
  assert.equal(line({ kind: "combat-damage", seat: 1, value: 2 }), "Opponent 1 dealt 2 combat damage to you");
});

test("attackers show their defender, seats count them, and combat damage reads in the log", () => {
  const view = table([
    object("bear", "creature", { tapped: true, attacking: 2, power: "3", toughness: "3" }),
    object("cmdr", "creature", { role: "commander", tapped: true, attacking: 2, power: "5", toughness: "5" }),
    object("theirs", "creature", { controller: 1, owner: 1, token: true }),
  ], { battlefield: ["bear", "cmdr", "theirs"] }, [opponent(1), opponent(2, { life: 33, commander_damage: { cmdr: 16 } })]);
  // The server deals combat damage to a copy and sends the outcome.
  view.computed.combat = { life: 40, commander_damage: {}, opponents: [{ life: 40, commander_damage: {} }, { life: 25, commander_damage: { cmdr: 21 } }] };
  const model = buildModel(view, options);
  assert.deepEqual(model.battlefield.flat().flatMap((lane) => lane.cards).map((c) => c.id), ["bear", "cmdr"]);
  const [one, two] = model.opponents!;
  assert.deepEqual(one.cards.map((c) => c.id), ["theirs"]);
  assert.equal(two.attackers, 2);
  assert.deepEqual(two.damage.map((b) => [b.key, b.value, b.tone]), [["damage:cmdr", 16, "bad"]]);
  // Each attacker wears its seat's number in that seat's colour.
  assert.deepEqual(cardMaker(view, options)("bear").attack, { seat: "opponent:2", short: "→ 2", label: "Attacking Opponent 2", tone: 2 });
  assert.deepEqual(model.opponents!.map((seat) => seat.tone), [1, 2]);
  // The seat previews what combat damage would do: 33 → 25 · 8 damage, +5 commander damage.
  assert.equal(one.incoming, null);
  const incoming = two.incoming as unknown as { life: number; damage: number; commander: { short: string; value?: number }[] };
  assert.deepEqual([incoming.life, incoming.damage], [25, 8]);
  assert.deepEqual(incoming.commander.map((b) => [b.short, b.value]), [["Test Creature", 5]]);
  // A face-down commander keeps its tally but shows only its public label.
  view.session.frame.objects.cmdr.face_down = true;
  const hidden = buildModel(view, options).opponents![1]!;
  const named = JSON.stringify([hidden.incoming, hidden.damage]);
  assert.ok(named.includes("Face-down 1") && !named.includes("Test Creature"), named);
  assert.deepEqual(hidden.damage.map((b) => [b.key, b.value]), [["damage:cmdr", 16]]);
  view.session.frame.objects.cmdr.face_down = false;
  // A refusal shows as the server words it, on every attacked seat.
  view.computed.combat = { refused: "Set Test Creature's power before combat damage" };
  assert.deepEqual(buildModel(view, options).opponents!.map((seat) => seat.incoming),
    [null, { refused: "Set Test Creature's power before combat damage" }]);
  const { play, sent } = recorder(view);
  play.combatDamage();
  assert.deepEqual(sent, [{ type: "combat-damage" }]);
  // Choosing the count already seated is still sent: it is the next game's count.
  play.setOpponents(2);
  assert.deepEqual(sent.splice(1), [{ type: "opponents", count: 2 }]);
  // Commander damage on a seat is its own tally.
  play.adapter.adjustPlayer!("damage:cmdr", 1, "opponent:2");
  play.adapter.adjustPlayer!("poison", 1, "opponent:2");
  play.adapter.setLife!(35, "opponent:2");
  assert.deepEqual(sent.slice(1), [
    { type: "commander-damage", seat: 2, id: "cmdr", delta: 1 },
    { type: "player-counter", name: "poison", delta: 1, seat: 2 },
    { type: "life", value: 35, seat: 2 },
  ]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { step: 1, turn: 3, seat: 0, ...entry } as LogEntry));
  assert.equal(line({ kind: "attack", target: 2, cards: ["creature", "walker"] }), "Attacked Opponent 2 with Test Creature, Test Walker");
  assert.equal(line({ kind: "combat-damage", target: 2, value: 7, cards: ["creature"], amounts: [5] }),
    "Dealt 7 combat damage to Opponent 2, commander damage: Test Creature 5");
  assert.equal(line({ kind: "combat-damage", target: 2, value: 7, cards: ["creature"], amounts: [5], private: true }),
    "Dealt 7 combat damage to Opponent 2, 5 of it commander damage");
  assert.equal(line({ kind: "defeat", target: 2, name: "commander" }), "Opponent 2 lost the game to 21 commander damage");
  assert.equal(line({ kind: "control", target: 1, cards: ["creature"] }), "Gave control of Test Creature to Opponent 1");
  assert.equal(line({ kind: "token", target: 1, cards: ["creature"], count: 1 }), "Created Test Creature for Opponent 1");
  assert.equal(line({ kind: "life", target: 1, value: 37, delta: -3 }), "Opponent 1 lost 3 life (37)");
});

test("your own commander under a dummy's control tallies commander damage against you (CR 903.10a)", () => {
  const view = table([
    object("cmdr", "creature", { role: "commander", controller: 1, control: [1], tapped: true, attacking: 0, power: "4", toughness: "4" }),
  ], { battlefield: ["cmdr"] }, [opponent(1)]);
  view.session.frame.player.commander_damage = { cmdr: 17 };
  view.computed.combat = { life: 36, commander_damage: { cmdr: 21 }, opponents: [{ life: 40, commander_damage: {} }] };
  const { player } = buildModel(view, options);
  assert.deepEqual(player.damage!.map((b) => [b.key, b.value]), [["damage:cmdr", 17]]);
  const incoming = player.incoming as unknown as { life: number; damage: number; commander: { short: string; value?: number }[] };
  assert.deepEqual([incoming.life, incoming.damage, incoming.commander.map((b) => [b.short, b.value])], [36, 4, [["Test Creature", 4]]]);
  const { play, sent } = recorder(view, 1);
  play.adapter.adjustPlayer!("damage:cmdr", 1);
  assert.deepEqual(sent, [{ type: "commander-damage", seat: 0, id: "cmdr", delta: 1 }]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { step: 1, turn: 3, seat: 0, ...entry } as LogEntry));
  assert.equal(line({ kind: "commander-damage", delta: 1, cards: ["creature"] }), "Added 1 commander damage from Test Creature to you");
});

test("with no opponents the table is the solo table: no seats, attack actions, attack targets or seat colours", () => {
  const view = table([object("bear", "creature")], { battlefield: ["bear"] });
  const model = buildModel(view, options);
  assert.deepEqual(model.opponents, []);
  assert.equal(cardMaker(view, options)("bear").attack, null);
  const { play } = recorder(view);
  const menu = play.adapter.menu({ id: "bear", ids: ["bear"], group: ["bear"], zone: "battlefield" });
  assert.ok(!menu.some((item) => item.id === "attack" || item.id === "control" || item.id === "take-control"));
  assert.equal(play.adapter.canDrop!(["bear"], { zone: "opponent:1" }), false);
  assert.equal(play.adapter.seatMenu, undefined);
  assert.equal(play.adapter.addToSeat, undefined);
});

test("a seat attacks with every untapped creature, adds a token for itself, and is marked out by hand into a pill", () => {
  const view = table([
    object("bear", "creature"),
    object("tired", "creature", { tapped: true }),
    object("land", "land", { row: "lands" }),
  ], { battlefield: ["bear", "tired", "land"] }, [opponent(1), opponent(2), opponent(3, { defeated_turn: 9 })]);
  const { play, sent, opened } = recorder(view);
  const items = play.adapter.seatMenu!("opponent:2");
  assert.deepEqual(items.map((item) => item.label), ["Attack with all untapped creatures", "Play a deck…", "Mark out of the game"]);
  items[0]!.onSelect!();
  items[1]!.onSelect!();
  items[2]!.onSelect!();
  assert.deepEqual(sent, [{ type: "attack", ids: ["bear"], defender: 2 }, { type: "out", seat: 2 }]);
  assert.deepEqual(play.adapter.seatMenu!("player"), [], "your own board never attacks you, and you are never marked out");
  const theirs = recorder(view, 1).play;
  assert.deepEqual(theirs.adapter.seatMenu!("player").map((item) => item.id), ["attack-all"], "a shown board's creatures may attack you");
  // A defender under attack can always clear its attackers, its own board shown or not.
  const attacked = table([object("bear", "creature", { controller: 1, attacking: 0 })], { battlefield: ["bear"] }, [opponent(1)]);
  assert.deepEqual(recorder(attacked).play.adapter.seatMenu!("player").map((item) => item.id), ["attack-clear"]);
  assert.deepEqual(play.adapter.seatMenu!("opponent:3"), [], "a seat already out takes nothing");
  play.adapter.addToSeat!("opponent:1");
  play.adapter.addToSeat!("player");
  play.adapter.addToSeat!("opponent:3");
  assert.deepEqual(opened, ["deck 2", "token 1", "token 0"], "every seat in the game, yours too, makes its own tokens");
  const out = buildModel(view, options).opponents![2]!.out;
  assert.deepEqual(out, { label: "Opponent 3, out on turn 9", short: "Opp 3 · Out T9" });
  // Playing another seat's side keeps every chip in the band where it was.
  assert.equal(buildModel(view, options).seatOrder, undefined);
  assert.deepEqual(buildModel(view, { ...options, side: 2 }).seatOrder, ["player", "opponent:1", "opponent:2", "opponent:3"]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { step: 1, turn: 3, seat: 0, ...entry } as LogEntry));
  assert.equal(line({ kind: "defeat", target: 2 }), "Marked Opponent 2 out of the game");
  // An older session's detected loss reads as it was logged.
  assert.equal(line({ kind: "defeat", target: 3, name: "life" }), "Opponent 3 lost the game at 0 life or less");
});

test("a drag outlines only places that would change something", () => {
  const view = table([object("gone", "creature"), object("bear", "creature")], { graveyard: ["gone"], battlefield: ["bear"] });
  const { play } = recorder(view);
  assert.equal(play.adapter.canDrop!(["gone"], { zone: "graveyard" }), false);
  assert.equal(play.adapter.canDrop!(["gone"], { zone: "exile" }), true);
  assert.equal(play.adapter.canDrop!(["bear"], { zone: "battlefield", lane: "permanents" }), true);
});

test("a stack dropped on a seat asks how many attack; a single card or a selection attacks at once", () => {
  const view = table([
    object("h1", "creature"), object("h2", "creature"),
    object("h3", "creature", { tapped: true, attacking: 1 }), object("h4", "creature", { tapped: true, attacking: 2 }),
  ], { battlefield: ["h1", "h2", "h3", "h4"] }, [opponent(1), opponent(2)]);
  const { play, sent, opened } = recorder(view);
  // h3 already attacks seat 1, so only h1 and h2 can be sent there.
  play.adapter.move(["h1", "h2", "h3"], { zone: "opponent:1", stack: true });
  assert.deepEqual([opened, sent], [["attack 1: h1 h2"], []]);
  play.adapter.move(["h1", "h2"], { zone: "opponent:2" });
  assert.deepEqual(sent, [{ type: "attack", ids: ["h1", "h2"], defender: 2 }]);
  // Attackers stack together whichever seat each attacks.
  const make = cardMaker(view, options);
  assert.equal(make("h3").stackKey, make("h4").stackKey);
  assert.notEqual(make("h3").stackKey, make("h1").stackKey, "an attacker never stacks with a creature at home");
});

test("a seat playing a deck shows its own side: hand, piles, panel and library actions are its own", () => {
  const deck = { deck: { id: 2, name: "Other" }, opening: { stage: "playing" as const, mulligans: 0, bottom: [] } };
  const view = table([
    object("h0", "creature"), object("l0", "land"), object("bear", "creature"),
    object("h1", "instant", { owner: 1, controller: 1 }), object("l1a", "land", { owner: 1, controller: 1 }), object("l1b", "land", { owner: 1, controller: 1 }),
    object("c1", "walker", { owner: 1, controller: 1, role: "commander" }),
  ], { hand: ["h0", "h1"], library: ["l1a", "l0", "l1b"], battlefield: ["bear"], command: ["c1"] }, [opponent(1, deck), opponent(2)]);
  view.session.frame.active = 1;
  const theirs = buildModel(view, { ...options, side: 1 });
  assert.deepEqual(theirs.hand.cards.map((c) => c.id), ["h1"]);
  assert.equal(theirs.piles.find((p) => p.id === "library")!.count, 2);
  // Its piles name the seat, so a viewer who may not act for it cannot drag them.
  assert.ok(theirs.piles.every((p) => p.seat === "opponent:1"));
  assert.deepEqual([theirs.player.id, theirs.player.name, theirs.player.tone, theirs.player.active], ["opponent:1", "Opponent 1", 1, true]);
  assert.deepEqual(theirs.player.zones[0]!.cards.map((c) => c.id), ["c1"]);
  // You sit in the band; the seat's commander counts on every other player.
  assert.deepEqual(theirs.opponents!.map((seat) => [seat.id, seat.name]), [["player", "You"], ["opponent:2", "Opponent 2"]]);
  assert.ok(theirs.opponents!.every((seat) => seat.damage.some((badge) => badge.key === "damage:c1")));
  const yours = buildModel(view, options);
  assert.deepEqual(yours.hand.cards.map((c) => c.id), ["h0"]);
  assert.equal(yours.piles.find((p) => p.id === "library")!.count, 1);
  assert.ok(yours.piles.every((p) => p.seat === undefined));
  assert.equal(yours.player.active, undefined);
  assert.equal(yours.opponents![0]!.active, true);
  assert.ok(!yours.opponents![0]!.damage.some((badge) => badge.key === "damage:c1"), "never its own commander under its own control");

  const { play, sent } = recorder(view, 1, 1);
  play.libraryActions().find((item) => item.id === "draw-bottom")!.onSelect();
  play.adapter.adjustPlayer!("poison", 1);
  play.adapter.menu({ id: "bear", ids: ["bear"], group: ["bear"], zone: "battlefield" }).find((item) => item.id === "take-control")!.onSelect!();
  play.tokenCopy(["bear"]);
  assert.deepEqual(sent, [
    { type: "draw", count: 1, bottom: true, seat: 1 },
    { type: "player-counter", name: "poison", delta: 1, seat: 1 },
    { type: "control", ids: ["bear"], seat: 1 },
    { type: "token", copy_id: "bear", for: 1 },
  ]);
  // Any opponent may take a deck or go back to its board.
  assert.deepEqual(recorder(view).play.adapter.seatMenu!("opponent:1").map((item) => item.id), ["attack-all", "deck", "board-only", "out"]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { step: 1, turn: 3, seat: 0, ...entry } as LogEntry));
  assert.equal(line({ kind: "deck", target: 1, on: true, name: "Other" }), "Dealt Other to Opponent 1");
  assert.equal(line({ kind: "deck", target: 1, on: false }), "Put Opponent 1 back to board only");
  assert.equal(line({ kind: "move", seat: 1, from: "graveyard", to: "hand", cards: ["instant"] }), "Opponent 1 returned Test Instant to their hand from the graveyard");
});

test("the board always has its three lanes, and a card dragged into another lane moves there", () => {
  const empty = buildModel(table([], {}), options).battlefield;
  assert.deepEqual(empty.map((row) => row.map((lane) => [lane.id, lane.cards.length])), [[["creatures", 0]], [["permanents", 0]], [["lands", 0]]]);
  const view = table([object("c", "creature"), object("a", "aura", { row: "permanents" })], { battlefield: ["c", "a"] });
  const { play, sent } = recorder(view);
  assert.ok(play.adapter.canDrop!(["a"], { zone: "battlefield", lane: "lands", before: null }));
  play.adapter.move(["a"], { zone: "battlefield", lane: "lands", before: null });
  play.adapter.move(["c"], { zone: "battlefield", lane: "permanents", before: "a" });
  assert.deepEqual(sent.map((action) => action.type === "move" ? [action.ids, action.zone, action.row] : action.type),
    [[["a"], "battlefield", "lands"], [["c"], "battlefield", "permanents"]]);
});

// A queued table like usePlaytest's: one edit at a time, a builder resolved
// at the front of the queue against the latest table. `hold` keeps the next
// edit of a type in flight until released.
function queuedTable(start: PlaytestView) {
  let current = start, queue: Promise<unknown> = Promise.resolve();
  const posted: PlaytestAction[] = [], held = new Map<string, () => void>(), waiting = new Set<string>();
  const step = (view: PlaytestView, action: PlaytestAction): PlaytestView => {
    const frame = structuredClone(view.session.frame);
    if (action.type === "draw") frame.zones.hand.push(frame.zones.library.shift()!);
    else frame.turn += 1; // any other edit changes the table
    return { ...view, session: { ...view.session, version: view.session.version + 1, frame } };
  };
  const act = (action: PlaytestAction | ((latest: PlaytestView) => PlaytestAction | null)) => {
    const run = queue.then(async () => {
      const resolved = typeof action === "function" ? action(current) : action;
      if (!resolved) return null;
      posted.push(resolved);
      if (waiting.delete(resolved.type)) await new Promise<void>((release) => held.set(resolved.type, release));
      current = step(current, resolved);
      return current;
    });
    queue = run;
    return run;
  };
  return { act, posted, latest: () => current, hold: (type: string) => waiting.add(type), release: (type: string) => { const go = held.get(type); assert.ok(go, `${type} is not in flight`); go(); } };
}

function offerOn(start: PlaytestView) {
  const t = queuedTable(start), toasts: { message: string; undo: () => void }[] = [], dismissed: number[] = [], drawn: string[][] = [];
  const offer = drawOffer({
    act: t.act, dismiss: (id) => dismissed.push(id), drawn: (ids) => drawn.push(ids), duration: 3000,
    message: (_next, ids) => `Drew ${ids.length}.`,
    toast: (message, options) => { toasts.push({ message, undo: options.action.onAction }); return toasts.length; },
  });
  return { ...t, offer, toasts, dismissed, drawn };
}
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
const library = () => table([object("a", "land", { row: "lands" }), object("b", "land", { row: "lands" })], { library: ["a", "b"] });

test("a draw's Undo undoes the draw, never an edit that landed after it", async () => {
  const plain = offerOn(library());
  await plain.offer.draw({ type: "draw", count: 1 } as PlaytestAction, plain.latest());
  assert.deepEqual(plain.drawn, [["a"]]);
  plain.toasts[0]!.undo();
  await settle();
  assert.deepEqual(plain.posted.map((a) => a.type), ["draw", "undo"]);

  // Draw, then start a move; Undo is clicked while the move is still in flight.
  const raced = offerOn(library());
  await raced.offer.draw({ type: "draw", count: 1 } as PlaytestAction, raced.latest());
  raced.hold("next-turn");
  const moving = raced.act({ type: "next-turn" } as PlaytestAction);
  await settle(); // the move is in flight
  raced.toasts[0]!.undo();
  assert.deepEqual(raced.dismissed, [1], "clicking Undo retires the toast");
  raced.release("next-turn");
  await moving;
  await settle();
  // The undo found the table changed since the draw and did nothing.
  assert.deepEqual(raced.posted.map((a) => a.type), ["draw", "next-turn"]);
});

test("a draw still in flight when the table goes offers no toast afterwards", async () => {
  const t = offerOn(library());
  t.hold("draw");
  const drawing = t.offer.draw({ type: "draw", count: 1 } as PlaytestAction, t.latest());
  await settle();
  t.offer.close(); // the playtester unmounts
  t.release("draw");
  await drawing;
  assert.deepEqual(t.toasts, []);
  assert.deepEqual(t.drawn, []);
});

test("the draw's offer goes once the table moves on from the draw", async () => {
  const t = offerOn(library());
  await t.offer.draw({ type: "draw", count: 1 } as PlaytestAction, t.latest());
  t.offer.seen(t.latest());
  assert.deepEqual(t.dismissed, []);
  await t.act({ type: "next-turn" } as PlaytestAction);
  t.offer.seen(t.latest());
  assert.deepEqual(t.dismissed, [1]);
});

test("playing another seat's side moves no chip: yours stays yours and first, the side's keeps its seat", () => {
  // Three seats at 1440x846, seven permanents on seat two, as Seat 2's board
  // shown from your side and then as Seat 2's own side.
  const mine = ["a", "b"].map((id) => object(id, "creature"));
  const theirs = ["creature", "twoFaced", "walker", "aura", "instant", "sorcery", "land"].map((oracle, n) =>
    object(`t${n}`, oracle, { owner: 2, controller: 2, row: n < 2 ? "creatures" : n < 6 ? "permanents" : "lands" }));
  const view = table([...mine, ...theirs], { battlefield: [...mine, ...theirs].map((o) => o.id) }, [opponent(1), opponent(2)]);
  const shown = buildModel(view, options), side = buildModel(view, { ...options, side: 2 });
  const shownBand = bandSeats(shown, "opponent:2"), sideBand = bandSeats(side, undefined);
  const chips = (band: typeof shownBand) => band.map(({ seat, self }) => [seat.id, self, Boolean(seat.out)]);
  assert.deepEqual(chips(shownBand).map(([id, self]) => [id, self]), [["player", true], ["opponent:1", false], ["opponent:2", false]]);
  assert.deepEqual(chips(sideBand), chips(shownBand));
  // Your chip's edits name your seat; the side's chip names its own.
  assert.deepEqual(sideBand.map(({ handle }) => handle), ["player", "opponent:1", "opponent:2"]);
  assert.deepEqual(sideBand.map(({ shown: board }) => board), [false, false, true]);
  const fit = (model: typeof shown, band: typeof shownBand, rows: typeof shown.battlefield) =>
    fitCards({ width: 1440, height: 846, hand: 7, opening: false, seats: band.map(({ seat }) => ({ out: Boolean(seat.out) })), rows: rows.map((row) => row.map((lane) => ({ slots: lane.cards.length, tapped: 0, tucked: 0, attached: 0 }))) });
  const before = fit(shown, shownBand, shown.opponents!.find((seat) => seat.id === "opponent:2")!.battlefield!);
  const after = fit(side, sideBand, side.battlefield);
  assert.deepEqual(after.seatWidths, before.seatWidths);
  assert.equal(new Set(before.seatWidths).size, 1, `${before.seatWidths}`);
});

test("the bar's phase track: Space steps, drawing into Draw and untapping on Untap while those toggles are on; Next turn follows End", () => {
  const on = DEFAULT_TOGGLES, quiet = { untap: false, draw: false, skip: false }, skip = { ...on, skip: true };
  assert.deepEqual(stepForward("untap", on), { type: "phase", phase: "upkeep" });
  assert.deepEqual(stepForward("upkeep", on), { type: "phase", phase: "draw", draw: true });
  assert.deepEqual(stepForward("upkeep", quiet), { type: "phase", phase: "draw" });
  assert.deepEqual(stepForward("draw", on), { type: "phase", phase: "main" });
  assert.deepEqual(stepForward("end", on), { type: "next-turn" });
  assert.deepEqual(stepForward("end", quiet), { type: "next-turn", untap: false });
  assert.deepEqual(nextTurn(quiet), { type: "next-turn", untap: false });
  // Skipping passes over Upkeep and End, both ways.
  assert.deepEqual(stepForward("untap", skip), { type: "phase", phase: "draw", draw: true });
  assert.deepEqual(stepForward("main2", skip), { type: "next-turn" });
  assert.deepEqual(stepBack("draw", skip), { type: "phase", phase: "untap", untap: true });
  // Back never draws; nothing comes before Untap.
  assert.deepEqual(stepBack("main", on), { type: "phase", phase: "draw" });
  assert.equal(stepBack("untap", on), null);
  // A click jumps: forward past Draw draws, the current step does nothing.
  assert.deepEqual(stepTo("untap", "combat", on), { type: "phase", phase: "combat", draw: true });
  assert.deepEqual(stepTo("main", "untap", quiet), { type: "phase", phase: "untap" });
  assert.equal(stepTo("main", "main", on), null);
  // Toggles default on, skip off, from nothing or anything unreadable.
  assert.deepEqual(decodeToggles(null), on);
  assert.deepEqual(decodeToggles("{"), on);
  assert.deepEqual(decodeToggles('{"draw":false,"skip":true}'), { untap: true, draw: false, skip: true });
});
