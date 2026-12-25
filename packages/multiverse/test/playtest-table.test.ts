import { test } from "node:test";
import assert from "node:assert/strict";
import type { PlaytestAction, PlaytestView, TableCard, TableObject } from "../web/src/api/client.ts";
import { playtestActions } from "../web/src/features/playtest/playAdapter.ts";
import type { TableHost } from "../web/src/features/playtest/playPicks.ts";
import { buildModel, cardMaker, liveStats, publicNames, type ModelOptions } from "../web/src/features/playtest/playModel.ts";
import { describe, lineText, listedCards, logTurns, publicEntry, type LogEntry } from "../web/src/features/playtest/playLog.ts";
import { commanderless, faceDownSaid, fixAll, fixRow, fixRows, settled, tableRow } from "../web/src/features/playtest/boardFixes.ts";
import { boardStart, dealtHandle, NO_CHOICES, opponentModes, shownBy } from "../web/src/features/playtest/boardStart.ts";
import { recalled, toRemember } from "../web/src/features/playtest/rulesMemory.ts";
import { keepBoard } from "../web/src/features/playtest/keepBoard.ts";
import { drawOffer } from "../web/src/features/playtest/drawOffer.ts";
import { tableOffers } from "../web/src/features/playtest/tableOffers.ts";
import { DEFAULT_TOGGLES, decodeToggles, nextTurn, stepBack, stepForward, stepTo } from "../web/src/features/playtest/phaseTrack.ts";

// Placeholder cards: the adapter reads only type lines and face counts.
const cards: Record<string, TableCard> = {
  creature: { oracle_id: "creature", name: "Test Creature", type_line: "Creature — Test", faces: [] },
  walker: { oracle_id: "walker", name: "Test Walker", type_line: "Legendary Planeswalker — Test", faces: [] },
  sword: { oracle_id: "sword", name: "Test Sword", type_line: "Artifact — Equipment", faces: [] },
  aura: { oracle_id: "aura", name: "Test Aura", type_line: "Enchantment — Aura", faces: [] },
  twoFaced: { oracle_id: "twoFaced", name: "Front // Back", faces: [{ name: "Front", type_line: "Creature" }, { name: "Back", type_line: "Creature" }] },
  instant: { oracle_id: "instant", name: "Test Instant", type_line: "Instant", faces: [] },
  sorcery: { oracle_id: "sorcery", name: "Test Sorcery", type_line: "Sorcery", faces: [] },
  treasure: { oracle_id: "treasure", name: "Treasure", type_line: "Token Artifact — Treasure", faces: [] },
  land: { oracle_id: "land", name: "Test Land", type_line: "Land", faces: [] },
  dual: { oracle_id: "dual", name: "Test Dual", type_line: "Land", oracle_text: "({T}: Add {U} or {B}.)", faces: [] },
  rock: { oracle_id: "rock", name: "Test Rock", type_line: "Artifact", oracle_text: "{T}: Add {C}{C}.", faces: [] },
  sage: { oracle_id: "sage", name: "Test Sage", type_line: "Artifact", oracle_text: "{1}, {T}: Add two mana in any combination of colors.", faces: [] },
  adventurer: { oracle_id: "adventurer", name: "Giant // Stomp", faces: [{ name: "Giant", type_line: "Creature" }, { name: "Stomp", type_line: "Instant — Adventure" }] },
  room: { oracle_id: "room", name: "Hall // Yard", faces: [{ name: "Hall", type_line: "Enchantment — Room", mana_cost: "{1}{R}" }, { name: "Yard", type_line: "Enchantment — Room", mana_cost: "{4}{R}" }] },
};

function object(id: string, oracle_id: string, extra: Partial<TableObject> = {}): TableObject {
  return { id, oracle_id, token: false, role: "card", owner: 0, controller: 0, tapped: false, face: 0, face_down: false,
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
    computed: { counts: {} as never, can_undo: false, can_redo: false },
  } as PlaytestView;
}

function recorder(view: PlaytestView, shown = 0, side = 0, host: Partial<TableHost> = {}) {
  const sent: PlaytestAction[] = [], opened: string[] = [];
  const play = playtestActions(view, (action) => {
    const resolved = typeof action === "function" ? action(view) : action;
    if (resolved) sent.push(resolved);
  }, {
    openGallery: (pile) => opened.push(`${pile} gallery`),
    openLibrary: () => opened.push("library panel"),
    pick: () => {},
    openToken: (seat) => opened.push(`token ${seat}`),
    askAttack: (ids, seat) => opened.push(`attack ${seat}: ${ids.join(" ")}`),
    chooseDeck: (seat) => opened.push(`deck ${seat}`),
    tapAttackers: DEFAULT_TOGGLES.tapAttackers, ...host,
  }, shown, side);
  return { play, sent, opened };
}
const options: ModelOptions = { drawn: [] };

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

test("opening choices leave table moves available, including the companion zone when present", () => {
  const view = table([object("h1", "creature"), object("h2", "creature")], { hand: ["h1", "h2"] });
  view.session.frame.opening.stage = "choosing" as never;
  const { play: { adapter: opening }, sent } = recorder(view);
  opening.activate("h1", "hand", "click", true);
  assert.deepEqual(sent, [{ type: "bottom", ids: ["h1"] }]);
  assert.equal(opening.canDrop!(["h1"], { zone: "battlefield", before: null }), true);
  assert.equal(opening.canDrop!(["h2"], { zone: "hand", before: "h1" }), true);
  const playing = recorder(table([object("h1", "creature")], { hand: ["h1"] })).play.adapter;
  assert.equal(playing.canDrop!(["h1"], { zone: "companion", before: null }), false);
  const companion = table([object("h1", "creature"), object("k", "creature", { role: "companion" })], { hand: ["h1"], companion: ["k"] });
  assert.equal(recorder(companion).play.adapter.canDrop!(["h1"], { zone: "companion", before: null }), true);
});

test("a drag into the hand brings only what would stay there: a hand selection reorders, and a token never arrives", () => {
  const view = table([object("h", "creature"), object("b", "creature"), object("t", "creature", { token: true }), object("m", "creature", { covered: ["u"] }), object("u", "creature")],
    { hand: ["h"], battlefield: ["b", "t", "m"] });
  const { intoHand } = recorder(view).play.adapter;
  // A merged pile arrives as every card in it (CR 731.3).
  assert.deepEqual([intoHand!(["h", "b"]), intoHand!(["b", "t"]), intoHand!(["m"])], [["h"], ["b"], ["m", "u"]]);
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

test("any hand card can be exiled face down with or without a Foretell mark", () => {
  const view = table([object("i", "instant"), object("x", "instant", { face_down: true, foretold: { turn: 1, seat: 0 } })],
    { hand: ["i"], exile: ["x"] });
  const { play, sent } = recorder(view);
  const menu = play.adapter.menu({ id: "i", ids: ["i"], group: ["i"], zone: "hand" });
  // Without printed foretell, Foretell waits under More; exiling face down is one of the moves.
  const rows = menu.flatMap((item) => item.id === "more" || item.id === "move" ? item.items! : [item]);
  for (const id of ["foretell", "exile-down"]) rows.find((item) => item.id === id)!.onSelect!();
  const move = { type: "move", ids: ["i"], zone: "exile", row: undefined, index: undefined };
  assert.deepEqual(sent, [{ ...move, intent: "foretell" }, { ...move, face_down: true }]);
  const x = cardMaker(view, options)("x");
  // Foretold this turn, it is cast from the next (CR 702.143a): the mark is not lit yet.
  assert.deepEqual([x.faceDown, x.face.name, x.hiddenFace?.name, x.marks?.map((m) => [m.short, m.tone])],
    [true, "Face-down card", "Test Instant", [["Foretold", "neutral"]]]);
});

test("an Adventure on the stack offers to resolve to exile", () => {
  const { play, sent } = recorder(table([object("a", "adventurer", { face: 1 })], { stack: ["a"] }));
  play.adapter.menu({ id: "a", ids: ["a"], group: ["a"], zone: "stack" }).find((item) => item.label === "Resolve to exile")!.onSelect!();
  assert.deepEqual(sent, [{ type: "move", ids: ["a"], zone: "exile", intent: "resolve" }]);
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
  // dragged to the battlefield is only put there; one dragged off the stack
  // to the graveyard only moves, since it may have been countered.
  play.adapter.move(["l", "c", "i"], { zone: "battlefield", before: null, lane: "lands" });
  play.adapter.move(["si"], { zone: "graveyard", before: null });
  play.adapter.move(["c"], { zone: "stack", before: null });
  assert.deepEqual(sent.splice(0), [
    { type: "batch", actions: [
      { type: "move", ids: ["l"], zone: "battlefield", row: "lands", intent: "land" },
      { type: "move", ids: ["i"], zone: "battlefield", row: "lands" },
      { type: "move", ids: ["c"], zone: "battlefield", row: "lands", intent: "cast" },
    ] },
    { type: "move", ids: ["si"], zone: "graveyard" },
    { type: "move", ids: ["c"], zone: "stack", intent: "cast" },
  ]);
});

test("the library opens its panel, its search the Gallery, where a drag reorders it; its top shows only when revealed, never during a look", () => {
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
  assert.deepEqual(opened, ["library gallery", "library panel", "graveyard gallery"]);
  // Only the Gallery's own order takes the library's cards back, where dropped: last is the bottom.
  assert.equal(play.adapter.canDrop!(["a"], { zone: "library", before: null }), false);
  play.adapter.move(["a"], { zone: "library", before: null, ordered: true });
  assert.deepEqual(sent.at(-1), { type: "move", ids: ["a"], zone: "library" });
});
test("the log reads by turn and hides undone steps", () => {
  const view = table([], {});
  const s = view.session;
  s.frame.turn = 2;
  s.frame.step = 4;
  s.log = [
    { step: 1, turn: 0, seat: 0, kind: "mulligan", value: 2 },
    { step: 1, turn: 0, seat: 0, kind: "keep", value: 6, count: 1, private: true },
    { step: 2, turn: 1, seat: 0, kind: "land", cards: ["creature"], count: 1, from: "hand", to: "battlefield" },
    { step: 3, turn: 2, seat: 0, kind: "draw", cards: ["walker"], count: 1, from: "library", to: "hand", private: true },
    { step: 4, turn: 2, seat: 0, kind: "cast", cards: ["walker"], count: 1, from: "hand", to: "battlefield" },
    // Undone: kept for redo, not shown.
    { step: 5, turn: 2, seat: 0, kind: "mill", cards: ["aura"], count: 1, from: "library", to: "graveyard" },
    // As another player sees a draw: no names.
    { step: 4, turn: 2, seat: 1, kind: "draw", count: 2, from: "library", to: "hand", private: true },
  ];
  assert.deepEqual(logTurns(s).map((t) => [t.label, t.lines.map((l) => l.text)]), [
    ["Opening hand", ["Mulliganed", "Kept 6, bottomed a card"]],
    ["Turn 1", ["Played Test Creature"]],
    // A private draw reads as a count, even to its owner.
    ["Turn 2", ["Drew a card", "Cast Test Walker", "Opponent 1 drew 2 cards"]],
  ]);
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
test("an Aura or Equipment dropped on a card's middle attaches in one step and at its edge only moves; an Aura also goes on a player or straight from the hand", () => {
  const view = table([object("sword", "sword"), object("on", "aura", { attached_to: "bear" }), object("bear", "creature"),
    object("foe", "creature", { owner: 1, controller: 1, attacking: 0 }), object("held", "aura"), object("grip", "sword")], { battlefield: ["sword", "on", "bear", "foe"], hand: ["held", "grip"] }, [opponent(1)]);
  const { play: { adapter }, sent } = recorder(view);
  const drop = (id: string, at: { card: string } | { zone: string }) => {
    const place = { zone: "battlefield", before: null, ...at };
    if (!adapter.canDrop!([id], place)) return null;
    adapter.move([id], place);
    return sent.splice(0);
  };
  assert.deepEqual(drop("sword", { card: "foe" }), [{ type: "attach", id: "sword", host: "foe" }]);
  assert.deepEqual(drop("on", { zone: "opponent:1" }), [{ type: "attach", id: "on", host: null, player: 1 }]);
  assert.deepEqual(drop("held", { card: "bear" }), [{ type: "batch", actions: [{ type: "move", ids: ["held"], zone: "battlefield", intent: "cast" }, { type: "attach", id: "held", host: "bear" }] }]);
  // Where it already is, an Equipment still in the hand, and a card's edge are the lane's: the card is only put there.
  assert.deepEqual([drop("on", { card: "bear" }), drop("grip", { card: "bear" })], [null, null]);
  assert.equal(adapter.canDrop!(["sword"], { zone: "battlefield", before: null, card: "bear", edge: true }), false);
});

test("a resolving Aura asks what it goes on and arrives attached in one step; resolved again it goes on nothing, and a recorded target needs no question", () => {
  const view = table([object("a", "aura"), object("bear", "creature")], { stack: ["a"], battlefield: ["bear"] });
  let picking: TableHost["picking"] = null;
  const pick = (next: typeof picking) => { picking = next; };
  recorder(view, 0, 0, { pick }).play.resolve(["a"]);
  const asked = recorder(view, 0, 0, { pick, picking });
  assert.deepEqual([asked.sent, asked.play.adapter.candidate!("bear")?.label], [[], "Attach"]);
  const resolve = { type: "move", ids: ["a"], zone: "battlefield", intent: "resolve" }, both = { type: "batch", actions: [resolve, { type: "attach", id: "a", host: "bear" }] };
  asked.play.adapter.choose!("bear");
  asked.play.resolve(["a"]);
  view.session.frame.objects.a!.targets = [{ id: "bear" }];
  const told = recorder(view, 0, 0, { pick });
  told.play.resolve(["a"]);
  assert.deepEqual([asked.sent, told.sent, picking], [[both, resolve], [both], null]);
});
test("an Aura cast from the hand asks the same way and arrives attached in one cast step, or on nothing when cast again (Skip)", () => {
  const view = table([object("a", "aura"), object("bear", "creature")], { hand: ["a"], battlefield: ["bear"] });
  let picking: TableHost["picking"] = null;
  const pick = (next: typeof picking) => { picking = next; };
  recorder(view, 0, 0, { pick }).play.adapter.activate("a", "hand", "double", false);
  const asked = recorder(view, 0, 0, { pick, picking });
  assert.deepEqual([asked.sent, asked.play.adapter.candidate!("bear")?.label], [[], "Attach"]);
  asked.play.adapter.choose!("bear");
  asked.play.cast(["a"]);
  const cast = { type: "move", ids: ["a"], zone: "battlefield", intent: "cast" };
  assert.deepEqual(asked.sent, [{ type: "batch", actions: [cast, { type: "attach", id: "a", host: "bear" }] }, cast]);
  // A foretold one, face down in exile, asks too.
  const foretold = table([object("f", "aura", { face_down: true }), object("bear", "creature")], { exile: ["f"], battlefield: ["bear"] });
  const later = recorder(foretold, 0, 0, { pick });
  later.play.cast(["f"]);
  assert.deepEqual([later.sent, picking], [[], { kind: "attach", id: "f", arriving: "exile" }]);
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
  assert.deepEqual(sent, [{ type: "attack", ids: ["bear", "animated"], defender: 2, tap: true }]);
  // The menu offers the same, by seat, without the defeated player.
  const menu = play.adapter.menu({ id: "bear", ids: ["bear"], group: ["bear"], zone: "battlefield" });
  const attack = menu.find((item) => item.id === "attack");
  assert.deepEqual(attack?.items?.slice(0, 2).map((item) => item.label), ["Opponent 1", "Opponent 2"]);
  // An opponent's permanent can be taken back; yours can be given away.
  assert.ok(play.adapter.menu({ id: "lent", ids: ["lent"], group: ["lent"], zone: "battlefield" }).some((item) => item.id === "take-control"));
  assert.ok(menu.some((item) => item.id === "control"));
});
test("seats count attackers and track manual life and commander damage edits", () => {
  const view = table([
    object("bear", "creature", { tapped: true, attacking: 2, power: "3", toughness: "3" }),
    object("cmdr", "creature", { role: "commander", tapped: true, attacking: 2, power: "5", toughness: "5" }),
    object("theirs", "creature", { controller: 1, owner: 1, token: true }),
    object("jace", "walker", { controller: 2, owner: 2 }), object("raider", "creature", { attacking: 2, attacking_permanent: { id: "jace", name: "Test Walker" } }),
  ], { battlefield: ["bear", "cmdr", "theirs", "jace", "raider"] }, [opponent(1), opponent(2, { life: 33, commander_damage: { cmdr: 16 } })]);
  const model = buildModel(view, options);
  assert.deepEqual(model.battlefield.flat().flatMap((lane) => lane.cards).map((c) => c.id), ["bear", "cmdr", "raider"]);
  const [one, two] = model.opponents!;
  assert.deepEqual(one.cards.map((c) => c.id), ["theirs"]);
  assert.equal(two.attackers, 3);
  assert.deepEqual(two.damage.map((b) => [b.key, b.value, b.tone]), [["damage:cmdr", 16, "bad"]]);
  // Each attacker wears its seat's number in that seat's colour.
  assert.deepEqual(cardMaker(view, options)("bear").attack, { seat: "opponent:2", short: "→ 2", label: "Attacking Opponent 2", tone: 2 });
  // One attacking a planeswalker names it there.
  assert.equal(cardMaker(view, options)("raider").attack!.short, "→ Test");
  assert.deepEqual(model.opponents!.map((seat) => seat.tone), [1, 2]);
  // A face-down commander keeps its tally but shows only its public label.
  view.session.frame.objects.cmdr.face_down = true;
  const hidden = buildModel(view, options).opponents![1]!;
  const named = JSON.stringify(hidden.damage);
  assert.ok(named.includes("Face-down 1") && !named.includes("Test Creature"), named);
  assert.deepEqual(hidden.damage.map((b) => [b.key, b.value]), [["damage:cmdr", 16]]);
  view.session.frame.objects.cmdr.face_down = false;
  const { play, sent } = recorder(view);
  // Choosing the count already seated is still sent: it is the next game's count.
  play.setOpponents(2);
  assert.deepEqual(sent, [{ type: "opponents", count: 2 }]);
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
  assert.equal(line({ kind: "defeat", target: 2, name: "commander" }), "Opponent 2 lost the game to 21 commander damage");
  assert.equal(line({ kind: "control", target: 1, cards: ["creature"] }), "Gave control of Test Creature to Opponent 1");
  assert.equal(line({ kind: "token", target: 1, cards: ["creature"], count: 1 }), "Created Test Creature for Opponent 1");
  assert.equal(line({ kind: "life", target: 1, value: 37, delta: -3 }), "Opponent 1 lost 3 life (37)");
});
test("the bearer stands apart from identical creatures and the seat shows times tempted", () => {
  const view = table([object("a", "creature"), object("b", "creature")], { battlefield: ["a", "b"] });
  Object.assign(view.session.frame.player, { ring_bearer: "b", temptations: 3 });
  const model = buildModel(view, options), [a, b] = model.battlefield[0][0].cards;
  assert.notEqual(a.stackKey, b.stackKey);
  assert.deepEqual([b.marks?.[0]?.key, model.player.counters.find((c) => c.key === "temptations")?.value], ["ring-bearer", 3]);
});
test("permanents holding different cards never pile", () => {
  const held = (card: string) => ({ exiled_with: { cards: [card], shown: "" } });
  const view = table([object("a", "creature", held("x")), object("b", "creature", held("y")), object("x", "room"), object("y", "walker")], { battlefield: ["a", "b"], exile: ["x", "y"] });
  const [a, b] = buildModel(view, options).battlefield[0][0].cards;
  assert.notEqual(a.stackKey, b.stackKey);
});
test("a door of a Room, or of a copy of one, locks by hand: the locked half is marked and unlocks on a click, the log names the door, and Rooms locked apart never group", () => {
  const view = table([object("r1", "creature", { copied: "room", locked: ["right"] }), object("r2", "room")], { battlefield: ["r1", "r2"] });
  const [locked, open] = buildModel(view, options).battlefield[0][0].cards;
  assert.deepEqual([locked.doors, open.doors], [[{ name: "Hall", locked: false, cost: "{1}{R}" }, { name: "Yard", locked: true, cost: "{4}{R}" }], undefined]);
  assert.notEqual(locked.stackKey, open.stackKey);
  const { play, sent } = recorder(view);
  assert.deepEqual([play.adapter.door!("r1", 0), play.adapter.door!("r1", 1)], [null, "Unlock Yard"]);
  play.adapter.openDoor!("r1", 1);
  assert.deepEqual(sent, [{ type: "door", id: "r1", half: "right", locked: false }]);
  assert.equal(lineText(describe(view.session, { step: 1, turn: 1, seat: 0, kind: "door", cards: ["room"], count: 1, value: 1, on: true } as LogEntry)), "Unlocked Yard");
});
test("a permanent another seat owns carries its owner and says so; your own carries none", () => {
  const make = cardMaker(table([object("stolen", "creature", { owner: 2 }), object("bear", "creature")], { battlefield: ["stolen", "bear"] }, [opponent(1), opponent(2)]), options);
  assert.deepEqual([make("stolen").owner, make("stolen").facts, make("bear").owner], [{ seat: "opponent:2", tone: 2 }, ["Owned by Opponent 2"], undefined]);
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
  assert.deepEqual(play.adapter.seatMenu!("opponent:1"), []);
  assert.equal(play.adapter.addToSeat, undefined);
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
  // A deck seat's chip names its commander and counts its hand; a board-only seat has neither.
  const chip = (i: number) => [yours.opponents![i]!.commander, yours.opponents![i]!.counters.find((b) => b.key === "hand")?.value];
  assert.deepEqual([chip(0), chip(1)], [["Test Walker", 1], [undefined, undefined]]);
  // A card's menu makes its own tokens, for the player who holds it.
  const treasure = { oracle_id: "treasure", name: "Treasure", type_line: "Token Artifact — Treasure", oracle_text: "", power: null, toughness: null, colors: "", image_normal: null };
  const maker = recorder(view, 1, 1, { tokensOf: (id) => id === "instant" ? [treasure] : undefined });
  maker.play.adapter.menu({ id: "h1", ids: ["h1"], group: ["h1"], zone: "hand" }).find((item) => item.id === "tokens")!.items![0]!.onSelect!();
  assert.deepEqual(maker.sent, [{ type: "token", oracle_id: "treasure", for: 1 }]);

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
  assert.deepEqual(recorder(view).play.adapter.seatMenu!("opponent:1").map((item) => item.id), ["attack-all", "hexproof", "shroud", "deck", "board-only", "out"]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { step: 1, turn: 3, seat: 0, ...entry } as LogEntry));
  assert.equal(line({ kind: "deck", target: 1, on: true, name: "Other" }), "Dealt Other to Opponent 1");
  assert.equal(line({ kind: "deck", target: 1, on: false }), "Put Opponent 1 back to board only");
  assert.equal(line({ kind: "attach", cards: ["aura"], labels: ["Test Creature"], on: true }), "Attached Test Aura to Test Creature");
  assert.equal(line({ kind: "transform", cards: ["twoFaced"], value: 1 }), "Transformed Front into Back");
  assert.equal(line({ kind: "move", seat: 1, from: "graveyard", to: "hand", cards: ["instant"] }), "Opponent 1 returned Test Instant to their hand from the graveyard");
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

/** The standing offers over a series of tables: what shows, and what taking it sends. */
function standingOffers() {
  const shown = new Map<number, { text: string; main: boolean | undefined; take: () => void }>(), sent: (PlaytestAction | null)[] = [];
  let id = 0, now: PlaytestView;
  const offers = tableOffers({ act: (build) => { sent.push(build(now)); }, dismiss: (gone) => shown.delete(gone),
    toast: (text, { action }) => { shown.set(++id, { text, main: action.main, take: action.onAction }); return id; } });
  return { offers, sent, now: () => [...shown.values()], texts: () => [...shown.values()].map((x) => x.text), see(view: PlaytestView) { now = view; offers.seen(view); } };
}
test("commanders that go to a graveyard or exile, whoever's, get one offer to the command zone until they leave it or the turn moves on", () => {
  const at = (zones: Partial<Frame["zones"]>, turn = 1) => {
    const view = table([object("mine", "walker", { role: "commander" }), object("theirs", "creature", { role: "commander", owner: 1, controller: 1 })], zones, [opponent(1)]);
    view.session.frame.turn = turn;
    return view;
  };
  const t = standingOffers();
  t.see(at({ battlefield: ["mine", "theirs"] }));
  t.see(at({ graveyard: ["mine"], exile: ["theirs"] }));
  t.now()[0]!.take();
  assert.deepEqual([t.texts(), t.sent], [["Test Walker & Test Creature went to the graveyard and exile."], [{ type: "move", ids: ["mine", "theirs"], zone: "command" }]]);
  t.see(at({ graveyard: ["mine"], command: ["theirs"] }));
  assert.deepEqual(t.texts(), ["Test Walker went to the graveyard."]);
  t.see(at({ graveyard: ["mine"], command: ["theirs"] }, 2));
  assert.deepEqual(t.texts(), []);
});
test("closing a library search offers Shuffle, the main choice once a card was taken, until it is shuffled", () => {
  const start = table(["a", "b", "c"].map((id) => object(id, "land")), { library: ["a", "b", "c"] }), t = standingOffers();
  const search = (closed: PlaytestView) => { t.see(start); t.offers.searching(0, start); t.see(closed); t.offers.searching(null, closed); };
  search(start);
  const quiet = t.now(), took = structuredClone(start);
  Object.assign(took.session.frame, { step: 1, zones: { ...took.session.frame.zones, library: ["b", "c"], hand: ["a"] } });
  search(took);
  assert.deepEqual([quiet, t.now()].map((all) => all.map((x) => x.main)), [[false], [true]]);
  t.now()[0]!.take();
  took.session.frame.step = 2;
  took.session.log.push({ step: 2, turn: 1, seat: 0, kind: "shuffle" } as LogEntry);
  t.see(took);
  assert.deepEqual([t.sent, t.texts()], [[{ type: "shuffle" }], []]);
});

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
test("the bar's phase track: Space steps, drawing into Draw and untapping on Untap while those toggles are on; Next turn follows End", () => {
  const on = DEFAULT_TOGGLES, quiet = { ...on, untap: false, draw: false, skip: false }, skip = { ...on, skip: true };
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
  assert.deepEqual(decodeToggles('{"draw":false,"skip":true}'), { ...on, draw: false, skip: true });
});

test("a recorded effect reaches the shared Effects panel and marks, lit from its source card", () => {
  const view = table([object("bear", "creature"), object("bolt", "instant")], { battlefield: ["bear"], stack: ["bolt"] }, [opponent(1)]);
  view.session.frame.effects = [{ id: "e", text: "+3/+3", source: { oracle_id: "instant", id: "bolt" }, controller: 0, cards: ["bear"], seats: [1],
    ends: "turn", tone: "good" }];
  const [effect] = buildModel(view, options).effects!;
  assert.deepEqual([effect!.source.name, effect!.source.id, effect!.affects, effect!.cards, effect!.seats, effect!.mark],
    ["Test Instant", "bolt", "Test Creature, Opponent 1", ["bear"], ["opponent:1"], { icon: "up", tone: "good" }]);
});

test("a permanent that entered this turn says so, and a roll reads as the live log words it", () => {
  const view = table([object("c", "creature", { entered: { turn: 1, seat: 0 } })], { battlefield: ["c"] }, [opponent(1)]);
  assert.equal(cardMaker(view, options)("c").facts![0], "Entered this turn");
  const roll = { step: 1, turn: 1, seat: 1, kind: "roll", roll: { kind: "coin", coins: [{ heads: true, won: true }] } } as LogEntry;
  assert.equal(lineText(describe(view.session, roll)), "Opponent 1 flipped a coin: heads (won)");
  const made = { step: 1, turn: 1, seat: 0, kind: "token", cards: ["creature"], count: 3, to: "battlefield" } as LogEntry;
  assert.equal(lineText(describe(view.session, made)), "Created Test Creature ×3");
  assert.equal(lineText(describe(view.session, { ...made, cards: ["creature", "creature", "creature"] })), "Created Test Creature ×3");
  const milled = { step: 1, turn: 1, seat: 0, kind: "mill", cards: ["aura", "creature", "aura"], count: 3 } as LogEntry, parts = describe(view.session, milled);
  const { head, cards } = listedCards(view.session, { key: "m", parts, text: lineText(parts), seat: 0, entry: milled })!;
  assert.deepEqual([lineText(head), cards.map((c) => [lineText([c.card]), c.n])], ["Milled 3", [["Test Aura", 2], ["Test Creature", 1]]]);
});
test("a drop on an attacker blocks it, the blocker names it, and marked damage steps on the counter panel", () => {
  const view = table([object("x", "creature", { owner: 1, controller: 1, attacking: 0 }), object("b", "walker"), object("c", "walker", { blocking: ["x"], damage: 2 })],
    { battlefield: ["x", "b", "c"] }, [opponent(1)]);
  const { play, sent } = recorder(view);
  play.adapter.move(["b"], { zone: "battlefield", card: "x" });
  play.adapter.adjustCounter!(["b"], play.adapter.counterKinds!("b")[0]!.key, 1);
  assert.deepEqual(sent, [{ type: "block", ids: ["b"], attackers: ["x"] }, { type: "damage", ids: ["b"], delta: 1 }]);
  // No line shows between two boards, so each mark says whom.
  assert.deepEqual(["c", "x"].flatMap((id) => cardMaker(view, options)(id).marks!.map((m) => [m.short, m.label])),
    [["Dmg", "Damage marked"], ["Blocks Test Creature", "Blocking Test Creature"], ["Blocked by Test Walker", "Blocked by Test Walker"]]);
});
test("a permanent can attack any other permanent with tapping switched off: its own side's under Your permanents, a land's Ring-bearer under More", () => {
  const view = table([object("bear", "creature"), object("land", "land", { row: "lands" }), object("down", "instant", { controller: 1, face_down: true })],
    { battlefield: ["bear", "land", "down"] }, [opponent(1)]);
  const { play, sent } = recorder(view, 0, 0, { tapAttackers: false });
  const menu = play.adapter.menu({ id: "land", ids: ["land"], group: ["land"], zone: "battlefield" });
  const sub = (id: string, list = menu) => list.find((item) => item.id === id)!.items!;
  sub("more").find((item) => item.id === "ring-bearer")!.onSelect!();
  assert.deepEqual(sub("attack").map((item) => item.id), ["attack-1", "attack-others", "attack-own"]);
  assert.deepEqual(sub("attack-others", sub("attack")).map((item) => item.id), ["attack-down"]);
  sub("attack-own", sub("attack")).find((item) => item.id === "attack-bear")!.onSelect!();
  play.adapter.move(["land"], { zone: "battlefield", card: "down" });
  assert.deepEqual(sent, [{ type: "ring-bearer", seat: 0, id: "land" },
    { type: "attack", ids: ["land"], defender: 0, permanent: "bear" },
    { type: "attack", ids: ["land"], defender: 1, permanent: "down" }]);
});
test("a card's printed abilities go on the stack, where one shows its source and copies or resolves as an ability", () => {
  const elf = { oracle_id: "elf", name: "Test Elf", faces: [], oracle_text: "Landfall — Whenever a land enters, draw a card.\n{T}: Add {G}. (Reminder.)" };
  const view = table([object("e", "elf"), object("a", "elf", { ability: { kind: "activated", text: "{T}: Add {G}." } })], { battlefield: ["e"], stack: ["a"] });
  view.session.cards.elf = elf;
  const { play, sent } = recorder(view);
  const menu = play.adapter.menu({ id: "e", ids: ["e"], group: ["e"], zone: "battlefield" });
  menu.find((item) => item.id === "activated")!.items![0]!.onSelect!();
  menu.find((item) => item.id === "triggered")!.items![0]!.onSelect!();
  play.adapter.menu({ id: "a", ids: ["a"], group: ["a"], zone: "stack" }).find((item) => item.id === "copy-ability")!.onSelect!();
  assert.deepEqual(sent, [{ type: "ability", source: "e", kind: "activated", text: "{T}: Add {G}." },
    { type: "ability", source: "e", kind: "triggered", text: "Landfall — Whenever a land enters, draw a card." },
    { type: "ability", source: "a", kind: "activated", text: "{T}: Add {G}." }]);
  const { name, typeLine, text } = cardMaker(view, options)("a").face;
  assert.deepEqual([name, typeLine, text], ["Test Elf: ability", "Activated ability", "{T}: Add {G}."]);
});

test("a modal spell or ability records its printed modes, in printed order, on the stack", () => {
  const cards: [string, string][] = [
    ["charm", "Kicker {2}\nChoose two. You may choose the same mode more than once.\n• Draw a card.\n• Destroy it."],
    ["retreat", "Landfall — Whenever a land enters, choose one —\n• Gain 1 life.\n• Draw a card.\nFlying"], ["raid", "Spree (Pay.)\n+ {1} — Destroy it."],
    ["season", "Choose up to five {P} worth of modes.\n{P} — Draw a card.\n{P}{P} — Destroy it."],
    // Only a trigger's modes, one of which says "choose", and a Saga's chapter: neither spell is modal.
    ["wizard", "When this enters, choose one —\n• Choose a card.\n• Draw a card."], ["saga", "I, II — Choose one —\n• Draw a card."]];
  const view = table([object("c", "charm", { modes: ["Destroy it"], copy: true }), object("r", "retreat"), object("s", "raid"), object("p", "season"), object("w", "wizard"), object("g", "saga"),
    object("a", "retreat", { ability: { kind: "triggered", text: "Landfall — Whenever a land enters, choose one —" }, modes: ["Gain 1 life"] })], { stack: ["c", "r", "s", "p", "w", "g", "a"] });
  for (const [id, oracle_text] of cards) view.session.cards[id] = { oracle_id: id, name: id, faces: [], oracle_text };
  const { play, sent } = recorder(view);
  const modes = (id: string) => play.adapter.menu({ id, ids: [id], group: [id], zone: "stack" }).find((item) => item.id === "modes")?.items;
  // The spell that carries a modal ability has no modes itself.
  assert.deepEqual(["r", "w", "g", "s", "p", "a"].map((id) => modes(id)?.map((item) => item.label)), [undefined, undefined, undefined, ["{1} — Destroy it"], ["{P} — Draw a card", "{P}{P} — Destroy it"], ["Gain 1 life", "Draw a card", "Clear modes"]]);
  // A second click in the open menu adds to the first.
  const open = modes("c")!;
  open[1]!.onSelect!();
  view.session.frame.objects.c.modes = ["Destroy it", "Destroy it"];
  open[0]!.onSelect!();
  view.session.frame.objects.c.modes = ["Destroy it"];
  modes("a")![0]!.onSelect!();
  assert.deepEqual(sent, [{ type: "modes", id: "c", modes: ["Destroy it", "Destroy it"] }, { type: "modes", id: "c", modes: ["Draw a card", "Destroy it", "Destroy it"] }, { type: "modes", id: "a", modes: [] }]);
  assert.deepEqual(cardMaker(view, options)("c").onStack?.lines, ["Copy", "Mode: Destroy it"]);
});
test("a stack object records its printed X and costs, the player's own words, and both halves of a fused card", () => {
  const view = table([object("s", "split"), object("k", "kick", { costs: ["Multikicker {1}", "Multikicker {1}", "Sacrificed Clue"], x: 3 })], { stack: ["s", "k"] });
  const half = (name: string, mana_cost: string) => ({ name, mana_cost, type_line: "Instant", oracle_text: `${name} text.\nFuse (Both.)` });
  view.session.cards.split = { oracle_id: "split", name: "Wear // Tear", faces: [half("Wear", "{1}{R}"), half("Tear", "{W}")] };
  view.session.cards.kick = { oracle_id: "kick", name: "Kick", type_line: "Sorcery", mana_cost: "{X}{R}", faces: [],
    oracle_text: "As an additional cost to cast this spell, sacrifice a creature.\nMultikicker {1} (Any number of times.)\nKicker {G} and/or {U}" };
  const { play, sent } = recorder(view), menu = (id: string) => play.adapter.menu({ id, ids: [id], group: [id], zone: "stack" });
  assert.deepEqual(["x", "fused"].map((id) => [menu("s"), menu("k")].map((items) => items.some((item) => item.id === id))), [[false, true], [true, false]]);
  const costs = menu("k").find((item) => item.id === "costs")!.items!;
  assert.deepEqual(costs.map((item) => [item.label, item.detail]), [["Sacrifice a creature", undefined], ["Multikicker {1}", "Paid ×2"], ["Kicker {G}", undefined], ["Kicker {U}", undefined],
    ["Sacrificed Clue", "Paid"], ["Clear extra costs", undefined], ["Other", undefined]]);
  costs[0]!.onSelect!();
  menu("k").find((item) => item.id === "x")!.input!.onSubmit("");
  menu("s").find((item) => item.id === "fused")!.onSelect!();
  assert.deepEqual(sent, [{ type: "costs", id: "k", costs: ["Sacrifice a creature", "Multikicker {1}", "Multikicker {1}", "Sacrificed Clue"] }, { type: "x", id: "k", x: null }, { type: "fused", id: "s", fused: true }]);
  const k = cardMaker(view, options)("k").onStack;
  assert.deepEqual([k?.lines, k?.paid], [["X = 3", "Multikicker {1} ×2", "Sacrificed Clue"], [0, 1, 2]]);
  view.session.frame.objects.s.fused = true;
  const { face } = cardMaker(view, options)("s"), { play: fused } = recorder(view);
  assert.deepEqual([face.name, face.manaCost, face.text], ["Wear // Tear", "{1}{R} // {W}", "Wear text.\nTear text.\nFuse (Both.)"]);
  assert.ok(!fused.adapter.menu({ id: "s", ids: ["s"], group: ["s"], zone: "stack" }).some((item) => item.id === "flip"));
});
test("Attack lists players, opposing planeswalkers and every battle first; Goaded by toggles one player for the whole selection", () => {
  const view = table([object("bear", "creature", { goaded: [1] }), object("ox", "creature"), object("mine", "siege"), object("own", "walker"), object("walk", "walker", { controller: 1 }),
    object("land", "land", { controller: 1 }), object("siege", "siege", { controller: 1 })], { battlefield: ["bear", "ox", "mine", "own", "walk", "land", "siege"] }, [opponent(1)]);
  view.session.cards.siege = { oracle_id: "siege", name: "Test Siege", type_line: "Battle — Siege", faces: [] };
  const { play, sent } = recorder(view), menu = play.adapter.menu({ id: "bear", ids: ["bear", "ox"], group: ["bear"], zone: "battlefield" });
  const attack = menu.find((item) => item.id === "attack")!.items!;
  assert.deepEqual(attack.map((item) => item.label), ["Opponent 1", "Test Walker (Opponent 1)", "Test Siege (You)", "Test Siege (Opponent 1)", "Other permanents", "Your permanents"]);
  assert.deepEqual(attack.slice(-2).map((item) => item.items!.map((x) => x.label)), [["Test Land (Opponent 1)"], ["Test Walker"]]);
  menu.find((item) => item.id === "goaded")!.items![1]!.onSelect!();
  assert.deepEqual(sent, [{ type: "goad", ids: ["bear", "ox"], by: 1, goaded: true }]);
  assert.ok(!menu.some((item) => item.id === "monstrous"));
  assert.deepEqual(cardMaker(view, options)("bear").marks!.map((mark) => mark.label), ["Goaded by Opponent 1"]);
});
test("while picking targets, graveyard and face-up exiled cards are candidates and a face-down exiled card is not", () => {
  const view = table([object("S", "sorcery", { targets: [{ id: "G" }] }), object("G", "creature"), object("E", "creature"),
    object("D", "creature", { face_down: true })], { stack: ["S"], graveyard: ["G"], exile: ["E", "D"] });
  const { play, sent } = recorder(view, 0, 0, { picking: { kind: "targets", id: "S" } });
  assert.deepEqual(["G", "E", "D"].map((id) => play.adapter.candidate?.(id)?.picked ?? null), [true, false, null]);
  play.adapter.choose?.("E");
  assert.deepEqual(sent, [{ type: "targets", id: "S", targets: [{ id: "G" }, { id: "E" }] }]);
  // The arrow to a card in the shown side's pile ends on that pile.
  assert.equal(buildModel(view, options).stack?.cards[0].onStack?.targets?.[0].pile, "graveyard");
  // Another seat's piles ride its seat, its ids carrying the seat, and an arrow ends there too.
  const theirs = buildModel(table([object("S", "sorcery", { targets: [{ id: "O" }] }), object("O", "creature", { owner: 2, controller: 2 })],
    { stack: ["S"], graveyard: ["O"] }, [opponent(1), opponent(2)]), options);
  assert.deepEqual(theirs.opponents![1]!.piles!.map((p) => [p.id, p.ids ?? null, p.top?.id ?? null, p.seat]),
    [["graveyard:opponent:2", ["O"], "O", "opponent:2"], ["exile:opponent:2", [], null, "opponent:2"], ["library:opponent:2", null, null, "opponent:2"]]);
  assert.equal(theirs.stack?.cards[0].onStack?.targets?.[0].pile, "graveyard:opponent:2");
});

test("Attach to… picks any other permanent or a seat on the table, and one click attaches and ends the pick", () => {
  const view = table([object("aura", "creature"), object("bear", "creature"), object("rider", "creature", { attached_to: "aura" })],
    { battlefield: ["aura", "bear", "rider"] }, [opponent(1)]);
  const picks: unknown[] = [];
  const { play, sent } = recorder(view, 0, 0, { picking: { kind: "attach", id: "aura" }, pick: (next) => picks.push(next) });
  assert.deepEqual(["bear", "opponent:1", "aura", "rider"].map((id) => play.adapter.candidate?.(id)?.label ?? null), ["Attach", "Attach", null, null]);
  play.adapter.choose?.("opponent:1");
  assert.deepEqual([sent, picks], [[{ type: "attach", id: "aura", host: null, player: 1 }], [null]]);
});

test("Merge with… picks a permanent and asks over or under; the pile is one card that names what is under it, a face-down card only to you", () => {
  const view = table([object("beast", "walker", { covered: ["bear", "down"] }), object("bear", "creature", { role: "commander", cast_count: 1 }), object("down", "twoFaced", { face_down: true }), object("aura", "aura")],
    { battlefield: ["beast", "aura"] }, [opponent(1)]);
  const asked: unknown[] = [];
  const { play } = recorder(view, 0, 0, { picking: { kind: "merge", id: "aura" }, askMerge: (...pair) => asked.push(pair) });
  assert.deepEqual(["beast", "aura", "bear", "opponent:1"].map((id) => play.adapter.candidate?.(id)?.label ?? null), ["Merge", null, null, null]);
  play.adapter.choose?.("beast");
  assert.deepEqual(asked, [["aura", "beast"]]);
  const pile = cardMaker(view, options)("beast");
  assert.deepEqual(pile.covered?.map((c) => [c.face.name, c.hiddenFace?.name, c.tag]), [["Test Creature", undefined, "Commander"], ["Face-down card", "Front", undefined]]);
  const line = (entry: Partial<LogEntry>) => lineText(describe(view.session, { turn: 1, ...entry } as LogEntry));
  assert.equal(line({ kind: "merge", cards: ["creature"], labels: ["Test Walker"], on: false, count: 1 }), "Merged Test Creature under Test Walker");
  assert.equal(line({ kind: "merge", cards: ["creature"], labels: ["Face-down 1", "Test Walker"], on: true, count: 1, private: true }), "Merged Face-down 1 over Test Walker");
  assert.equal(line({ kind: "split", cards: ["walker"], count: 1, value: 3 }), "Split Test Walker into its 3 cards");
});

test("Add mana offers printed mana first, then every colour; a {T} cost taps in the same step; a combination opens its split", () => {
  const view = table([object("r", "rock", { controller: 1 }), object("d", "dual"), object("s", "sage")], { battlefield: ["r", "d", "s"] }, [opponent(1)]);
  const { play, sent } = recorder(view);
  let closed = 0;
  const split: unknown[] = [], combine = (total: number, cost: string) => split.push(total, cost);
  const dual = play.manaChoices("d", () => closed++, combine), rock = play.manaChoices("r", () => closed++, combine);
  const sage = play.manaChoices("s", () => closed++, combine);
  assert.deepEqual([dual, rock].map((choices) => choices.map((c) => c.mana.join("") + c.label).join(" ")), ["U B W R G C", "CC W U B R G C"]);
  rock[0]!.choose();
  dual[2]!.choose();
  assert.equal(sage[0]!.label, "{1}, {T} · Any combination · 2");
  sage[0]!.choose();
  play.recordMana("s", { G: 1, U: 1 }, "{1}, {T}");
  assert.deepEqual(sent, [{ type: "batch", actions: [{ type: "mana", delta: { C: 2 }, seat: 1 }, { type: "tap", ids: ["r"], tapped: true }] },
    { type: "mana", delta: { W: 1 } }, { type: "batch", actions: [{ type: "mana", delta: { G: 1, U: 1 } }, { type: "tap", ids: ["s"], tapped: true }] }]);
  assert.deepEqual([closed, ...split], [2, 2, "{1}, {T}"]);
});

/** A mid-game table with one of everything a rules game can start from. */
function midGame() {
  const seen = { entered: { turn: 6, seat: 0 }, timestamp: 9 }, theirs = { owner: 1, controller: 1 };
  const view = table([
    object("big", "creature", { power: "5", toughness: "5", damage: 2, counters: { p1p1: 1 }, timestamp: 1 }), object("aura", "aura", { attached_to: "big", timestamp: 2 }),
    object("boss", "walker", { role: "commander", cast_count: 2, controller: 3, tapped: true, ...seen }), object("odd", "sorcery", { timestamp: 3 }),
    object("gold", "treasure", { token: true, timestamp: 4 }), object("copy", "creature", { token: true, timestamp: 5, counters: { p1p1: 1 } }), object("hidden", "creature", { face_down: true, timestamp: 6 }),
    object("trip", "adventurer"), object("spare", "land"), object("bot", "creature", { ...theirs, timestamp: 7 }), object("deck", "land", theirs),
  ], { battlefield: ["boss", "big", "aura", "odd", "gold", "copy", "hidden", "bot"], exile: ["trip"], hand: ["spare"], library: ["deck"] }, [
    opponent(1, { deck: { id: 2, name: "Bot" } as never, commander_damage: { boss: 7 } }), opponent(2, { defeated_turn: 4 }), opponent(3, { life: 12 }),
  ]);
  const f = view.session.frame;
  Object.assign(f, { turn: 6, lands_played: 1, phase: "main2" });
  Object.assign(f.player, { temptations: 2, ring_bearer: "big", mana: { R: 1 } });
  f.effects = [{ id: "e", text: "Can't block", cards: ["gone"], seats: [] }] as never;
  return { view, f };
}
const treasure = { ...cards.treasure, oracle_text: "Sac it.", colors: [], power: null, toughness: null, keywords: [], makers: Array.from({ length: 20 }, (_, n) => `maker${n}`) };

test("a mid-game table reaches the rules engine whole: what it recorded, what the engine can't take, and what nobody knows", () => {
  const { view, f } = midGame();
  const choices = { ...NO_CHOICES, removed: new Set(["spare"]) }, before = structuredClone(view), board = boardStart(view.session, { treasure } as never, choices);
  const [you, bot, idle] = board.seats as [any, any, any], on = Object.fromEntries(board.battlefield.map((x) => [x.handle, x]));
  assert.partialDeepStrictEqual(board, { active: 0, turn: 16, round: 6, step: "postcombat_main", lands_played: 1, unexplained: ["note"] });
  assert.deepEqual(Object.keys(on), ["big", "aura", "odd", "gold", "copy", "hidden", "bot", "boss"], "in timestamp order");
  assert.partialDeepStrictEqual(on, {
    big: { damage: "2", counters: [["+1/+1", "1"]], ring_bearer: true, unexplained: ["power_toughness_set"], ready: true }, aura: { attached_to: { permanent: "big" } },
    boss: { owner: 0, controller: 2, tapped: true, entered_this_turn: true, ready: false }, bot: { owner: 1, controller: 1 }, hidden: { face_down: "unknown" },
    gold: { kind: { token: { name: "Treasure", types: ["artifact"], subtypes: ["Treasure"], makers: treasure.makers.slice(0, 16) } } }, copy: { kind: { copy: { of: { card: { oracle_id: "creature" } }, card: null } }, counters: [["+1/+1", "1"]] },
  });
  assert.partialDeepStrictEqual(you, { ring_temptations: "2", mana: { R: "1" }, commanders: [{ card: "boss", casts: "2", damage: { 1: "7" } }], hand: [], exile: [{ handle: "trip", exiled: null }] });
  assert.deepEqual([board.seats.length, bot.library.length, idle.life, idle.library.length], [3, 1, "12", 100], "a seat that does nothing gets lands to draw");
  assert.deepEqual(opponentModes(f, choices), ["bot", "passive"]);
  assert.deepEqual(view, before);
  Object.assign(f.objects.big!, { prepared: true, monstrous: true });
  assert.deepEqual(fixRow(view, choices, { at: { card: "big" }, code: "status_not_allowed" }).fixes.map((x) => x.label), ["Clear prepared", "Clear monstrous"], "the player says which mark is wrong");
  f.opponents[1]!.monarch = true;
  assert.deepEqual(tableRow(view)!.fixes.map((x) => x.label), ["You", "Opponent 1", "Opponent 3"], "a monarch who left passes it on");
});

/** A deck of these cards dealt to Opponent 1, the first two to its hand. */
const dealt = (round: number, names: readonly string[]) => {
  const all = names.map((name, n) => ({ handle: dealtHandle(1, 9, round, n), oracle_id: name, name }));
  return { 1: { deck: { id: 9, name: "Elves" }, commanders: [], hand: all.slice(0, 2), library: all.slice(2) } };
};
test("a deck given to an opponent is dealt anew for each game, its left-out cards still out", () => {
  const f = table([], {}, [opponent(1)]).session.frame, first = dealt(1, ["land", "walker", "land", "creature"]);
  const choices = { ...NO_CHOICES, modes: { 1: "bot" as const }, deals: first, removed: new Set([first[1].hand[1]!.handle, first[1].library[0]!.handle]) };
  const saved = toRemember(f, choices, undefined), next = dealt(2, ["walker", "land", "creature", "land"]);
  assert.deepEqual(recalled(f, saved, first), choices);
  assert.deepEqual([...recalled(f, saved, next).removed].sort(), [next[1].hand[0]!.handle, next[1].library[1]!.handle].sort());
  assert.deepEqual(toRemember(f, recalled(f, saved, {}), saved), saved, "a deck not dealt yet is still remembered");
});

test("a card left out of a bot's dealt hand is replaced from the top of its library, and each row says whose card it is", () => {
  const view = table([object("mine", "walker"), object("own", "land", { owner: 2, controller: 2 })], { hand: ["mine"], library: ["own"] }, [opponent(1), opponent(2, { deck: { id: 2, name: "Bot" } as never })]);
  const deals = dealt(1, ["land", "walker", "sorcery", "creature"]), [, out] = deals[1].hand, choices = { ...NO_CHOICES, modes: { 1: "bot" as const }, deals };
  const cardsOf = (removed: string[]) => { const { hand, library } = (boardStart(view.session, {}, { ...choices, removed: new Set(removed) }).seats[1] as any); return [hand, library].map((zone) => zone.map((c: any) => c.oracle_id)); };
  assert.deepEqual([cardsOf([out!.handle]), cardsOf([])], [[["land", "sorcery"], ["creature"]], [["land", "walker"], ["sorcery", "creature"]]]);
  const rows = (picked: Parameters<typeof fixRows>[1]) => fixRows(view, picked, [out!.handle, "own", "mine"].map((card) => ({ at: { card }, code: "card_not_supported" })) as never).map((x) => x.from?.name);
  assert.deepEqual([rows(choices), rows({ ...choices, modes: {} })], [[undefined, "Opponent 1, Elves", "Opponent 2, Bot"], [undefined, "Opponent 1", "Opponent 2"]], "with the deck once several bots have one");
});

test("a game's board goes back into the playtest: one just begun there and back is the same, and a played one keeps what it can and names the rest", () => {
  const { view, f } = midGame(), choices = { ...NO_CHOICES, removed: new Set(["spare"]), adventure: { trip: false } };
  Object.assign(f.objects, { heron: object("heron", "creature", { covered: ["king"], timestamp: 10 }), king: object("king", "walker", { role: "commander", cast_count: 1 }), z: object("z", "land"), y: object("y", "land") });
  f.zones.battlefield.push("heron");
  f.zones.hand = ["z", "spare", "y"];
  f.day_night = "night";
  f.objects.hidden!.face_down_kind = "morph";
  f.objects.copy!.exiled_with = { cards: ["trip"], shown: shownBy(f, "copy") };
  f.objects.heron!.remembered = { answer: [{ chosen: "card_name", name: "Sol Ring" }], shown: shownBy(f, "heron") };
  const before = structuredClone(view);
  const start = (session: typeof view.session) => JSON.parse(JSON.stringify(boardStart(session, { treasure } as never, choices), (key, value) => key === "unexplained" ? [] : value));
  let n = 0;
  const started = start(view.session), keep = (board: object, dropped: object[] = [], session = view.session, left = [0, 1, 2]) => keepBoard({ session, started, kept: { board, seats: left, dropped } as never, seats: [0, 1, 3], cards: {},
    printings: { maker0: [treasure as never] }, decks: { 9: "Dealt" }, game: "game", newId: () => `new${++n}` });
  const sorted = structuredClone(started);
  sorted.seats[0].hand.reverse();
  const same = keep(sorted);
  assert.deepEqual(start({ ...view.session, frame: { ...f, ...same.action.frame } as never }), started);
  assert.deepEqual([same.action.frame.zones.hand, same.rows], [["z", "spare", "y"], []], "the hand keeps its order, and a card left out of the game stays where it was");

  const played = structuredClone(started), at = (handle: string) => played.battlefield.find((p: { handle: string }) => p.handle === handle);
  const token = Object.assign(at("gold").kind.token, { name: "Treasure Token" }), [you, bot] = played.seats;
  played.battlefield = played.battlefield.filter((p: { handle: string }) => !["odd", "hidden"].includes(p.handle));
  Object.assign(at("bot"), { controller: 0, merged: [{ handle: "odd", kind: at("aura").kind, owner: 0, back_face: false, face_down: null }] });
  for (const [handle, name] of [["e1", "Treasure Token"], ["e2", "Golem Token"], ["e3", "Golem Token"]]) played.battlefield.push({ ...structuredClone(at("gold")), handle, kind: { token: { ...token, name } } });
  played.battlefield.push({ ...structuredClone(at("copy")), handle: "e4", exiled_with: null });
  played.day_night = "day";
  you.hand = you.hand.filter((card: { handle: string }) => card.handle === "y");
  you.hand.unshift({ handle: "drawn", oracle_id: "land", counters: [], exiled: null, unexplained: [] });
  bot.library.push({ handle: "dealt:1:9:1:0", oracle_id: "land", counters: [], exiled: null, unexplained: [] });
  // The game's third player left; what they had taken went back.
  played.seats.pop();
  at("boss").controller = 0;
  const lost = (card: string, kind: string, source: string | null = "aura") => ({ at: { card }, kind, source });
  // With the second gone, the game's third player is the board's second.
  const second = structuredClone(started);
  second.seats.splice(1, 1);
  second.battlefield = second.battlefield.filter((p: { owner: number }) => p.owner !== 1);
  second.battlefield.find((p: { handle: string }) => p.handle === "boss").controller = 1;
  const without = keep({ ...second, step: "precombat_main", active: 1, round: 7 }, [], view.session, [0, 2]);
  assert.deepEqual([keep(sorted).moment, without.moment], [{ turn: "your turn 6", phase: "second main phase" }, { turn: "Seat 3's turn 7", phase: "first main phase" }]);
  assert.partialDeepStrictEqual(without.action.frame, { turn: 7, active: 3, objects: { boss: { controller: 3 } }, opponents: [{ defeated_turn: 7 }, { defeated_turn: 4 }, { defeated_turn: null, life: 12 }] });
  played.round = 8;
  const { action: { frame, made }, rows } = keep(played, [lost("bot", "temporary_effect"), lost("bot", "temporary_effect"), lost("e2", "delayed_trigger"), lost("e3", "delayed_trigger"), lost("deck", "play_permission")], view.session, [0, 1]);
  assert.deepEqual(rows.map((row) => `${row.count} ${row.title}: ${row.reason} ${row.source}`), ["1 Test Creature: An effect that would end later is lost. It stays under your control. Test Aura",
    "2 Golem: Something due to happen later won't. Test Aura", "1 A card in Opponent 1's library: Permission to play it is lost. null"], "alike rows are one, each card counted once, and a card you can't see stays unnamed");
  assert.partialDeepStrictEqual(frame, { turn: 8, day_night: "day", objects: { bot: { controller: 0, control: [0], covered: ["odd"] }, copy: { counters: { p1p1: 1 }, exiled_with: { cards: ["trip"] } } } });
  assert.deepEqual(frame.zones.battlefield.map((id) => frame.objects[id]!).filter((o) => o.token).map((o) => o.oracle_id), ["treasure", "creature", "treasure", made[0]!.oracle_id, made[0]!.oracle_id, "creature"], "the catalog's token, one made from the facts, or a copy of a card");
  assert.deepEqual([made.length, frame.opponents.map((o) => o.defeated_turn), frame.zones.library.length, frame.zones.hand], [1, [null, 4, 8], 2, ["spare", "y", "game:drawn"]], "a player who left is out, the added lands are gone, and a drawn card comes last");
  assert.deepEqual(keep(played, [], { ...view.session, cards: { ...view.session.cards, ...Object.fromEntries(made.map((card) => [card.oracle_id, card])) }, frame: { ...f, ...frame } as never }, [0, 1]).action, { type: "board", frame, made: [] }, "keeping it again changes nothing");
  token.colors = ["R"];
  assert.notEqual(keep(played, [], view.session, [0, 1]).action.frame.objects.gold!.oracle_id, "treasure", "a token that became another of its name isn't the old card");
  assert.deepEqual(at("heron").remembered, [{ chosen: "card_name", name: "Sol Ring" }]);
  // Cards that are copies: of a card's back with a choice, of the catalog's token, and one under another.
  const copyOf = (handle: string, of: object) => { at(handle).kind = { copy: { of, card: at(handle).kind.card.oracle_id } }; };
  copyOf("heron", { card: { oracle_id: "twoFaced" } });
  at("heron").back_face = true;
  copyOf("big", { token: { ...token, colors: [] } });
  copyOf("aura", { card: { oracle_id: "room" } });
  at("aura").unlocked = ["left"];
  at("bot").merged[0].kind = { copy: { of: { card: { oracle_id: "walker" } }, card: "aura" } };
  const copies = keep(played, [], view.session, [0, 1]), again = start({ ...view.session, cards: { ...view.session.cards, ...Object.fromEntries(copies.action.made.map((card) => [card.oracle_id, card])) }, frame: { ...f, ...copies.action.frame } as never });
  assert.deepEqual(["heron", "big", "aura", "odd"].map((id) => copies.action.frame.objects[id]!.copied), ["twoFaced", "treasure", "room", "walker"]);
  assert.deepEqual(copies.rows, []);
  for (const handle of ["heron", "aura", "bot"]) {
    const { kind, back_face, remembered, unlocked, merged } = again.battlefield.find((p: { handle: string }) => p.handle === handle), was = at(handle);
    assert.deepEqual({ kind, back_face, remembered, unlocked, merged }, { kind: was.kind, back_face: was.back_face, remembered: was.remembered, unlocked: was.unlocked, merged: was.merged });
  }
  assert.deepEqual(view, before);
});

test("a merged pile goes to the rules engine whole, its cards are asked about under their own names, and it is left out or split as one", () => {
  const view = table([object("heron", "creature", { covered: ["boss", "down"], timestamp: 1 }), object("boss", "walker", { role: "commander", cast_count: 2 }), object("down", "twoFaced", { face_down: true }),
    object("aura", "aura", { attached_to: "heron", timestamp: 2 })], { battlefield: ["heron", "aura"] });
  const sent = (choices = NO_CHOICES) => { const board = boardStart(view.session, {}, choices); return { field: board.battlefield, commanders: (board.seats[0] as any).commanders }; };
  const row = (card: string, code: unknown) => fixRow(view, NO_CHOICES, { at: { card }, code } as never), labels = (card: string, code: unknown) => row(card, code).fixes.map((x) => x.label);
  const how = row("down", "face_down_kind_unknown"), under = { owner: 0, back_face: false };
  assert.deepEqual([how.title, how.card, how.fixes.find((x) => x.label === "Manifest")!.act], ["Front (face down)", "heron", { type: "face-down", ids: ["down"], face_down: true, kind: "manifest" }]);
  view.session.frame.objects.down!.face_down_kind = "manifest";
  const [said] = faceDownSaid(view, NO_CHOICES);
  assert.deepEqual([said!.name, said!.fixes[said!.now]!.label, said!.fixes.map((x) => x.act)], ["Front (face down)", "Manifest", how.fixes.map((x) => x.act)], "an answer can be changed where it was given");
  const whole = sent();
  assert.partialDeepStrictEqual(whole, { commanders: [{ card: "boss", casts: "2" }], field: [{ handle: "heron", unexplained: [], merged: [
    { handle: "boss", kind: { card: { oracle_id: "walker" } }, face_down: null, ...under }, { handle: "down", kind: { card: { oracle_id: "twoFaced" } }, face_down: "manifest", ...under }] }, { handle: "aura", attached_to: { permanent: "heron" } }] });
  const refused = row("boss", "cannot_merge"), out = refused.fixes[1]!.choose!(NO_CHOICES), [kept] = settled(view, out);
  assert.deepEqual([refused.title, refused.card, refused.key, labels("boss", "cannot_merge"), refused.fixes[0]!.act], ["Test Creature", "heron", row("down", "cannot_merge").key, ["Split pile", "Leave it out of this game"], { type: "split", id: "heron" }]);
  assert.deepEqual([sent(out).field.map((x) => [x.handle, x.attached_to]), sent(out).commanders, kept!.name, sent(kept!.undo(out)).field.length], [[["aura", null]], [], "Test Creature", 2]);
  assert.deepEqual([NO_CHOICES, out].map((choices) => commanderless(view, choices)), [false, true], "only a game without the commander says what that costs");
  assert.deepEqual([row("boss", "remembers_x").title, labels("boss", "remembers_x")], ["Test Walker", ["Split pile", "Leave it out of this game"]]);
  const two = table([object("top", "creature", { covered: ["hall"] }), object("hall", "room"), object("heron", "creature", { covered: ["boss"] }), object("boss", "walker", { role: "commander" })], { battlefield: ["top", "heron"] });
  const legend = fixRow(two, NO_CHOICES, { at: { card: "top" }, code: { same_legend: { with: ["heron"] } } } as never);
  assert.deepEqual([boardStart(two.session, {}, NO_CHOICES).battlefield[0]!.unlocked, legend.fixes.map((x) => x.label)], [["left", "right"], ["The card", "The commander"]]);
  two.session.frame.objects.heron = object("heron", "creature", { copied: "walker" });
  assert.deepEqual(fixRow(two, NO_CHOICES, { at: { card: "top" }, code: { same_legend: { with: ["heron"] } } } as never).fixes.map((x) => x.label), ["The card", "The copy (Test Creature)"]);
  const copies = table([object("a", "walker", { token: true }), object("b", "walker", { token: true, face_down: true })], { battlefield: ["a", "b"] });
  const on = (card: string, code: unknown) => fixRow(copies, NO_CHOICES, { at: { card }, code } as never).fixes;
  assert.deepEqual([on("a", { same_legend: { with: ["b"] } })[0]!.act, on("b", "status_not_allowed").map((x) => x.label)], [{ type: "remove-token", ids: ["b"] }, ["Turn face up", "Remove token"]], "a token copy goes as a token");
});

test("Fix all makes every clear fix once, in one step, takes nothing twice, and leaves what only the player knows", () => {
  const goblin = { token: true, counters: {} }, view = table([object("t1", "treasure", goblin), object("t2", "treasure", goblin), object("big", "creature", { damage: 5, attacking: 1 }), object("aura", "aura"), object("odd", "sorcery"), object("land", "land"),
    object("lone", "creature", { attacking: 1 })], { battlefield: ["t1", "t2", "big", "aura", "odd", "land", "lone"] }, [opponent(1)]);
  view.session.frame.effects = [{ id: "e", text: "Can't block", cards: ["odd", "lone"], seats: [], ends: "turn", tone: "bad", source: null, controller: 0 }] as never;
  const note = { unexplained: { fact: "note" } }, attacking = { unexplained: { fact: "attacking" } };
  const rows = fixRows(view, NO_CHOICES, [["t1", "token_not_loaded"], ["t2", "token_not_loaded"], ["big", attacking], ["big", "remembers_x"], ["odd", "zone_not_allowed"], ["odd", note], ["lone", note], ["lone", attacking],
    ["aura", { remembers_choice: { asks: [] } }], ["aura", { remembers_exiled_card: { ask: [] } }], ["aura", "controller_mismatch"], ["land", { unexplained: { fact: "opening_hand" } }]] .map(([card, code]) => ({ at: { card }, code }) as never));
  const plan = fixAll(view, rows), said = plan.lines.map((x) => `${x.count} ${x.title}: ${x.label}${x.loses ? " (gone)" : ""}`);
  assert.deepEqual([rows.length, plan.rows, said], [12, 8, ["1 Test Creature: Leave it out of this game (gone)", "2 Treasure: Remove token (gone)", "1 Test Sorcery: Move to graveyard (gone)", "1 Test Sorcery: Clear effect", "1 Test Creature: Stop attacking"]]);
  assert.deepEqual([[...plan.choose(NO_CHOICES).removed], (plan.act as { actions: object[] }).actions], [["big"], [{ type: "effect-remove", ids: ["e"] }, { type: "remove-token", ids: ["t1"] }, { type: "remove-token", ids: ["t2"] }, { type: "move", ids: ["odd"], zone: "graveyard" },
    { type: "attack", ids: ["lone"], defender: null }]]);
});

test("a Clone nobody knows the copy of is asked what it copied, and one the game refuses as a copy is played as itself", () => {
  const view = table([object("clone", "clone", { role: "commander" }), object("bear", "creature"), object("land", "land"), object("other", "clone", { copied: "twoFaced", face: 1 }), object("hidden", "creature", { face_down: true })],
    { battlefield: ["clone", "bear", "land", "other", "hidden"] }), { objects } = view.session.frame;
  view.session.cards = { ...cards, clone: { oracle_id: "clone", name: "Clone", type_line: "Creature — Shapeshifter", oracle_text: "You may have this creature enter as a copy of any creature on the battlefield.", power: "0", toughness: "0", faces: [] } };
  const row = (card: string, code: unknown) => fixRow(view, NO_CHOICES, { at: { card }, code } as never), labels = (card: string, code: unknown) => row(card, code).fixes.map((x) => x.label);
  const dies = row("clone", { would_die: { reason: "zero_toughness" } }), leave = "Leave it out of this game", itself = { type: "copied", id: "other", oracle_id: null };
  assert.deepEqual([dies.fixes.map((x) => x.label), dies.fixes[1]!.act, fixAll(view, [dies]).rows], [["It copied Test Creature", "It copied Back", "Move to graveyard", leave], { type: "copied", id: "clone", oracle_id: "twoFaced", face: 1 }, 0]);
  const refused = row("other", "copy_not_loaded");
  assert.deepEqual([refused.fixes.map((x) => x.label), refused.fixes[0]!.act, fixAll(view, [refused]).act], [["Play it as itself", leave], itself, { type: "batch", actions: [itself] }]);
  Object.assign(objects.bear!, { copied: "clone", counters: { p1p1: 1 } });
  assert.equal(cardMaker(view, options)("bear").liveStats, "1/1", "counters change the size it copied");
  delete objects.bear!.copied;
  assert.deepEqual([publicNames(view)("other"), cardMaker(view, options)("other").marks!.map((mark) => mark.label)], ["Clone", ["Copy of Back"]]);
  for (const code of ["card_not_supported", "token_not_loaded", "token_size_unknown"]) assert.deepEqual(labels("other", code), ["Play it as itself", leave], "it is the copied card the game can't load");
  objects.other!.face_down = true;
  assert.deepEqual(labels("other", "status_not_allowed"), ["Turn face up", "Play it as itself", leave]);
  Object.assign(objects.other!, { face_down: false, face: 0, copied: "aura", attached_to: "bear" });
  assert.deepEqual([labels("other", "illegal_attachment"), labels("other", "status_not_allowed")], [["Move to graveyard"], [leave]], "a copy of an Aura is one");
});

test("a remembered choice is picked from the engine's own answers, one card at a time, and sent only while it fits", () => {
  const view = table([object("a", "land"), object("b", "land")], { battlefield: ["a", "b"] }), at = { card: "a" };
  const row = (asks: object[][], choices = NO_CHOICES) => fixRow(view, choices, { at, code: { remembers_choice: { asks: asks.map((answers) => ({ ask: "listed", answers })) } } } as never);
  const labels = (asks: object[][]) => row(asks).fixes.map((x) => x.label), none = "Nothing was chosen", leave = "Leave it out of this game";
  const words = ["Khans", "Dragons"].map((word) => ({ chosen: "word", word })), types = [{ chosen: "card_type", kind: "creature" }], colors = ["U", "R"].map((color) => ({ chosen: "color", color }));
  assert.deepEqual([labels([words]), labels([types]), labels([])], [["Khans", "Dragons", none, leave], ["Creature", none, leave], [none, leave]]);
  const color = row([colors]), choices = color.fixes.find((x) => x.label === "Red")!.choose!(NO_CHOICES);
  const sent = (picked = choices) => boardStart(view.session, {}, picked).battlefield.map((x) => x.nothing_chosen ? none : x.remembered);
  assert.deepEqual([sent(), settled(view, choices).map((x) => x.id), sent(settled(view, choices)[0]!.undo(choices))], [[[colors[1]], []], ["a"], [[], []]]);
  assert.deepEqual(sent(row([colors, types], choices).fixes[0]!.choose!(choices)), [[colors[1], types[0]], []], "a card with two choices asks the second after the first");
  assert.deepEqual(sent(color.fixes.find((x) => x.label === none)!.choose!(choices)), [none, []]);
  // A card's name and a number are the player's to give, then sent as the engine takes them.
  const given = (ask: object) => fixRow(view, NO_CHOICES, { at, code: { remembers_choice: { asks: [ask] } } } as never);
  const name = given({ ask: "card_name", filter: { without: ["land"] } }), number = given({ ask: "number", minimum: 0 });
  assert.deepEqual([name.fixes.map((x) => x.label), sent(name.name!.choose("Sol Ring").choose!(NO_CHOICES)), sent(number.number!.choose("3").choose!(NO_CHOICES))],
    [[none, leave], [[{ chosen: "card_name", name: "Sol Ring" }], []], [[{ chosen: "number", number: "3" }], []]]);
  for (const change of [{ face: 1 }, { face_down: true }]) {
    const was = structuredClone(view.session.frame.objects.a!);
    Object.assign(view.session.frame.objects.a!, change);
    assert.deepEqual([sent(), settled(view, choices)], [[[], []], []], "a card that now asks nothing sends nothing");
    view.session.frame.objects.a = was;
  }
});

test("a permanent whose text can leave an effect running loads once the player says none is, for this turn only", () => {
  const view = table([object("thief", "creature")], { battlefield: ["thief"] }), f = view.session.frame;
  const row = fixRow(view, NO_CHOICES, { at: { card: "thief" }, code: "remembers_effect" }), no = row.fixes[0]!.choose!(NO_CHOICES);
  const sent = (choices = no, turn = f.turn) => boardStart({ ...view.session, frame: { ...f, turn } }, {}, choices).battlefield[0]!.no_effect_running ?? false;
  assert.deepEqual([row.fixes.map((x) => x.label), fixAll(view, [row]).rows], [["No", "Leave it out of this game"], 0], "only the player knows");
  assert.deepEqual([sent(NO_CHOICES), sent(), sent(no, f.turn + 1), sent(settled(view, no)[0]!.undo(no)), sent(recalled(f, toRemember(f, no, undefined), {}))], [false, true, false, false, false], "it can be undone and isn't saved");
});

test("the cards a permanent exiled are ticked from the engine's list, sent only while they fit, and come back with the board", () => {
  const view = table([object("ring", "land"), object("light", "land"), object("x", "creature"), object("y", "creature"), object("z", "walker"), object("down", "creature", { face_down: true })],
    { battlefield: ["ring", "light"], exile: ["x", "y", "z"] }), f = view.session.frame, field = f.zones.battlefield;
  const row = (card: string, ask: string[] | null, choices = NO_CHOICES) => fixRow(view, choices, { at: { card }, code: { remembers_exiled_card: { ask } } });
  const labels = (ask: string[] | null) => row("ring", ask).fixes.map((x) => x.label), leave = "Leave it out of this game";
  const first = row("ring", ["x", "y", "z"]), choices = first.pick!.choose(["x", "z"]).choose!(NO_CHOICES);
  const sent = (picked = choices) => boardStart(view.session, {}, picked).battlefield.map((x) => x.exiled_with ?? null);
  assert.deepEqual([first.pick!.cards.map((x) => x.name), labels([]), labels(null)], [["Test Creature (1)", "Test Creature (2)", "Test Walker"], ["Nothing", leave], [leave]]);
  assert.equal(fixRows(view, NO_CHOICES, ["remembers_x", { remembers_exiled_card: { ask: null } }].map((code) => ({ at: { card: "ring" }, code }) as never)).length, 1, "one row where leaving it out is all there is");
  assert.deepEqual([sent(), row("light", ["x", "y", "z"], choices).pick!.cards.map((x) => x.id), sent(settled(view, choices)[0]!.undo(choices))], [[["x", "z"], null], ["y"], [null, null]]);
  assert.deepEqual(sent(first.fixes[0]!.choose!(choices)), [[], null]);
  f.zones.exile.push("down");
  assert.deepEqual(labels([]), [leave], "it may have exiled the face-down card, so it isn't said to have exiled nothing");

  const start = (removed: string[] = []) => JSON.parse(JSON.stringify(boardStart(view.session, {}, { ...choices, removed: new Set(removed) })));
  const keep = (dropped: object[] = [], started = start()) => keepBoard({ session: view.session, started, kept: { board: started, seats: [0], dropped } as never, seats: [0], cards: {}, printings: {}, decks: {}, game: "game", newId: () => "new" }).action.frame;
  assert.deepEqual([keep([{ at: { card: "down" }, kind: "linked_exile", source: "land" }]), keep([], start(["x"]))].map((frame) => frame.objects.ring!.exiled_with), [undefined, undefined], "one that also exiled a face-down card, or one left out, is asked about again");
  Object.assign(f, keep());
  assert.deepEqual(sent(NO_CHOICES), [["x", "z"], null], "starting again doesn't ask");
  f.zones.exile = f.zones.exile.filter((id) => id !== "x");
  assert.deepEqual([sent(), sent(NO_CHOICES)], [[["z"], null], [["z"], null]], "a card that left exile is dropped");
  f.objects[field[0]!]!.face_down = true;
  assert.deepEqual([sent(), settled(view, choices)], [[null, null], []], "a permanent that changed is asked about again");
});
