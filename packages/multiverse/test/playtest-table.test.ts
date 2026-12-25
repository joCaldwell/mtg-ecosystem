/** Playtest table model, adapter, privacy and draw-undo race contracts. */
import { test } from "node:test";
import assert from "node:assert/strict";
import type { PlaytestAction, PlaytestView } from "../web/src/api/client.ts";
import { playtestActions } from "../web/src/features/playtest/playAdapter.ts";
import type { TableHost } from "../web/src/features/playtest/playPicks.ts";
import { buildModel, cardMaker, publicNames } from "../web/src/features/playtest/playModel.ts";
import { describe, lineText, publicEntry, type LogEntry } from "../web/src/features/playtest/playLog.ts";
import { drawOffer } from "../web/src/features/playtest/drawOffer.ts";
import { DEFAULT_TOGGLES } from "../web/src/features/playtest/phaseTrack.ts";
import { object, opponent, options, table } from "./playtest-table-helpers.ts";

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

function queuedTable(start: PlaytestView) {
  let current = start, queue: Promise<unknown> = Promise.resolve();
  const posted: PlaytestAction[] = [], held = new Map<string, () => void>(), waiting = new Set<string>();
  const step = (view: PlaytestView, action: PlaytestAction): PlaytestView => {
    const frame = structuredClone(view.session.frame);
    if (action.type === "draw") frame.zones.hand.push(frame.zones.library.shift()!);
    else frame.turn += 1;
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
  // No line shows between two boards, so each mark says whom.
  const blocked = table([object("x", "creature", { owner: 1, controller: 1, attacking: 0 }), object("c", "walker", { blocking: ["x"], damage: 2 })],
    { battlefield: ["x", "c"] }, [opponent(1)]);
  assert.deepEqual(["c", "x"].flatMap((id) => cardMaker(blocked, options)(id).marks!.map((m) => [m.short, m.label])),
    [["Dmg", "Damage marked"], ["Blocks Test Creature", "Blocking Test Creature"], ["Blocked by Test Walker", "Blocked by Test Walker"]]);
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
