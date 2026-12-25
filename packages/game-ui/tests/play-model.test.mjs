import assert from "node:assert/strict";
import test from "node:test";
import { commanderShort, spokenMana } from "../src/play-model.ts";
import { guardAdapter, readOnlyAdapter, viewerModel } from "../src/play-adapter.ts";
import { effectBoard } from "../src/play-effect-model.ts";
import { attachmentTree, candidateCount, candidateSplit, fitLane, groupCards, pileCandidates, rowStacks, stackMove, tappedParts } from "../src/play-groups.ts";

const card = (id, attachments = []) => ({ id, face: { name: id }, attachments });

test("an attachment chain tucks every link under the host", () => {
  // A attached to B, B attached to C: C hosts B, B hosts A.
  const c = card("C", [card("B", [card("A")]), card("D")]);
  assert.deepEqual(attachmentTree(c).map(({ id }) => id), ["B", "A", "D"]);
});
test("a chip counts the host's candidates on its board, attachments included", () => {
  const offered = new Set(["B", "A", "x"]);
  const host = { candidate(id) { return offered.has(id) ? { label: "Target", picked: id === "A" } : null; } };
  const cards = [card("C", [card("B", [card("A")]), card("D")]), card("E")];
  // B, attached under C, counts; A, already picked, no longer does.
  assert.equal(candidateCount(cards, host), 1);
  assert.equal(candidateCount(cards, {}), 0);
  assert.equal(candidateCount([], host), 0);
  // A card holding two of the host's choices, such as two triggers of one permanent, counts both.
  const two = { candidate(id) { return id === "E" ? { label: "2 choices", count: 2 } : null; } };
  assert.equal(candidateCount(cards, two), 2);
  // A quiet offer, such as a land that only taps for mana, is not counted.
  const quiet = { candidate(id) { return id === "E" ? { label: "Activate mana ability", quiet: true } : id === "D" ? { label: "Activate" } : null; } };
  assert.equal(candidateCount(cards, quiet), 1);
  // Its piles count the host's candidates among their cards, quiet ones aside.
  const piles = [{ id: "g", label: "Graveyard", count: 3, ids: ["x", "E", "y"] }, { id: "l", label: "Library", count: 9 }];
  assert.equal(pileCandidates(piles, { candidate: (id) => id === "x" ? { label: "Target" } : id === "E" ? { label: "Mana", quiet: true } : null }), 1);
});
test("a stack of attackers of different seats comes apart by seat while one of them is picked", () => {
  const cards = ["a", "b", "c"].map((id, i) => ({ id, face: { name: "Human" }, stackKey: "human", attack: { seat: `seat:${i % 2}`, short: "", label: `Attacking ${i % 2}`, tone: i % 2 } }));
  const ids = (host) => groupCards(cards, candidateSplit(host)).map((group) => group.ids);
  assert.deepEqual([ids({ candidate: () => null }), ids({ candidate: () => ({ label: "Target" }) })], [[["a", "b", "c"]], [["a", "c"], ["b"]]]);
});
test("a stack with some cards tapped stays one slot, its tapped and untapped parts each a stack", () => {
  const forest = (id, tapped) => ({ id, face: { name: "Forest" }, stackKey: "forest", tapped });
  const cards = [forest("a", true), forest("b", false), forest("c", true), forest("d", false), { id: "e", face: { name: "Bear" } }];
  const [group, bear] = groupCards(cards);
  assert.deepEqual(group.ids, ["a", "b", "c", "d"]);
  const [up, down] = tappedParts(group);
  // Each part's top card is the one its click taps or untaps.
  assert.deepEqual([up.ids, up.card.id, down.ids, down.card.id], [["b", "d"], "d", ["a", "c"], "c"]);
  assert.equal(tappedParts(bear), null);
  assert.equal(tappedParts(groupCards([forest("f", true), forest("g", true)])[0]), null);
  // The slot is a tapped card wide, with a stack's edges and room for the tapped part's badges.
  assert.deepEqual(fitLane(cards), { slots: 2, tapped: 1, tucked: 0, attached: 0, stacked: 1, split: 1, afterTapped: 0, covered: 0, attackerJoins: 0 });
});

const zone = (id, cards = []) => ({ id, label: id, cards });
const tableOf = (battlefield, opponents) => ({
  player: { name: "You", life: 40, counters: [], designations: [], zones: [] },
  battlefield: [[{ id: "creatures", label: "Creatures", cards: battlefield }]],
  hand: zone("hand", [{ id: "h1", face: { name: "Held" } }]), piles: [], opponents,
});
const hostAdapter = (calls) => ({
  activate: () => false, menu: () => [{ id: "tap", label: "Tap" }], canDrag: () => true, canDrop: () => true,
  move: (ids, place) => calls.push(["move", ids, place.seat]), setLife: (v, seat) => calls.push(["life", seat]),
  adjustPlayer: () => {}, toggleDesignation: () => {}, counterKinds: () => [],
  adjustCounter: (ids) => calls.push(["counter", ids]), addToSeat: () => {},
});

test("dragging any copy of a stack within its row moves the whole stack to the gap, and beside its own place moves nothing", () => {
  const card = (id, name, extra = {}) => ({ id, face: { name }, tapped: false, stackKey: name, ...extra });
  // Two Islands lie apart in the row's order, one is tapped, one is set apart from the rest.
  const row = [card("x", "Forest"), card("i1", "Island", { tapped: true }), card("y", "Swamp"), card("i2", "Island"), card("i3", "Island", { stackPart: "blocked" })];
  const shown = (cards) => rowStacks(groupCards(cards)).map((stack) => stack.join("+"));
  assert.deepEqual(shown(row), ["x", "i1+i2+i3", "y"]);
  const drop = (id, before) => {
    const moving = stackMove(rowStacks(groupCards(row)), [id], before);
    if (!moving) return null;
    const rest = row.filter((c) => !moving.includes(c.id)), at = before === null ? rest.length : rest.findIndex((c) => c.id === before);
    return shown([...rest.slice(0, at), ...row.filter((c) => moving.includes(c.id)), ...rest.slice(at)]);
  };
  for (const id of ["i1", "i2", "i3"]) {
    assert.deepEqual([drop(id, null), drop(id, "x"), drop(id, "y")], [["x", "y", "i1+i2+i3"], ["i1+i2+i3", "x", "y"], null], id);
  }
});

test("a seat the viewer may not act for shows read-only: public faces, no drag, drop, menu or edit", () => {
  const secret = { name: "Secret Commander" };
  const hidden = { id: "fd", face: { name: "Face-down 1" }, faceDown: true, hiddenFace: secret,
    covered: [{ face: { name: "Face-down card" }, faceDown: true, hiddenFace: secret, tag: "Secret Commander" }],
    attachments: [{ id: "aura", face: { name: "Aura" }, faceDown: true, hiddenFace: secret }] };
  const seat = { id: "opponent:1", name: "Opponent 1", life: 40, counters: [], damage: [], designations: [],
    cards: [hidden], battlefield: [[{ id: "creatures", label: "Creatures", cards: [hidden] }]] };
  const calls = [], adapter = hostAdapter(calls);
  // Absent, every seat is granted, as in a playtest: the model is the host's.
  const open = viewerModel(adapter, tableOf([], [seat]));
  assert.equal(open.model.opponents[0], seat);
  assert.equal(guardAdapter(adapter, open.actable), adapter);
  const host = { ...adapter, canAct: (id) => id !== "opponent:1" };
  const view = viewerModel(host, tableOf([], [seat]));
  assert.equal(view.readOnly("opponent:1"), true);
  // Nothing anywhere in the seat names a hidden face (CR 708.5).
  assert.doesNotMatch(JSON.stringify(view.model.opponents), /Secret Commander|hiddenFace/);
  assert.equal(view.model.opponents[0].cards[0].face.name, "Face-down 1");
  const ro = guardAdapter(host, view.actable);
  assert.equal(ro.activate("fd", "battlefield", "click", true), true, "a click is handled as nothing, never an action or a selection");
  assert.deepEqual(ro.menu({ id: "fd", ids: ["fd"], group: ["fd"], zone: "battlefield" }), []);
  assert.equal(ro.canDrag("fd", "battlefield"), false);
  assert.equal(ro.canDrop(["h1"], { zone: "battlefield", seat: "opponent:1" }), false, "no drop onto a board the viewer may not act for");
  assert.equal(ro.canDrop(["h1"], { zone: "opponent:1" }), true, "the seat itself stays a target to attack");
  ro.move(["h1"], { zone: "battlefield", seat: "opponent:1" });
  ro.setLife(1, "opponent:1");
  // The seat's own controls are off entirely.
  for (const edit of ["setLife", "adjustPlayer", "toggleDesignation", "counterKinds", "adjustCounter", "addToSeat", "seatMenu"])
    assert.equal(readOnlyAdapter(host)[edit], undefined, edit);
  assert.deepEqual(calls, []);
});

test("a hand the viewer may not act for shows only as many backs", () => {
  const hand = { ...zone("hand", [{ id: "secret-1", face: { name: "Secret Tutor" } }, { id: "secret-2", face: { name: "Sol Ring" } }]), seat: "opponent:1" };
  const host = { ...hostAdapter([]), canAct: (id) => id !== "opponent:1" };
  const view = viewerModel(host, { ...tableOf([], []), hand });
  assert.equal(view.model.hand.cards.length, 2);
  assert.ok(view.model.hand.cards.every((c) => c.faceDown && c.seat === "opponent:1"));
  assert.doesNotMatch(JSON.stringify(view.model.hand), /Secret Tutor|Sol Ring|secret-/);
  assert.ok(view.model.hand.cards.every((c) => !view.actable(c.id)), "a back is not actable");
  // In a playtest every seat is the player's: the hand shows whole.
  assert.equal(viewerModel({ ...host, canAct: () => true }, { ...tableOf([], []), hand }).model.hand.cards[0].face.name, "Secret Tutor");
  // A card's own seat decides, even in a hand that names none.
  const mixed = zone("hand", [{ id: "mine", face: { name: "Forest" } }, { id: "theirs", face: { name: "Secret Tutor" }, seat: "opponent:1" }]);
  const seen = viewerModel(host, { ...tableOf([], []), hand: mixed });
  assert.equal(seen.model.hand.cards[0].face.name, "Forest");
  assert.ok(seen.actable("mine"));
  assert.doesNotMatch(JSON.stringify(seen.model.hand.cards[1]), /Secret Tutor|theirs/);
  assert.equal(seen.actable(seen.model.hand.cards[1].id), false);
});
test("visibility and permission follow each card's own seat, never its host's", () => {
  const secret = { name: "Secret Commander" };
  // Their face-down card on your creature; your face-down card on theirs.
  const theirs = { id: "their-aura", face: { name: "Face-down 1" }, faceDown: true, hiddenFace: secret, seat: "opponent:1" };
  const mine = { id: "my-aura", face: { name: "Face-down 2" }, faceDown: true, hiddenFace: { name: "My Morph" } };
  const yours = { id: "bear", face: { name: "Bear" }, attachments: [theirs] };
  const seat = { id: "opponent:1", name: "Opponent 1", life: 40, counters: [], damage: [], designations: [],
    cards: [], battlefield: [[{ id: "creatures", label: "Creatures", cards: [{ id: "ogre", face: { name: "Ogre" }, attachments: [{ ...mine, seat: undefined }] }] }]] };
  const calls = [], host = { ...hostAdapter(calls), canAct: (id) => id !== "opponent:1" };
  // The viewer's own attachment in the other seat's area says so.
  const view = viewerModel(host, tableOf([yours], [{ ...seat, battlefield: [[{ ...seat.battlefield[0][0],
    cards: [{ ...seat.battlefield[0][0].cards[0], attachments: [{ ...mine, seat: "player" }] }] }]] }]));
  const host2 = { ...host, canAct: (id) => id === "player" };
  const view2 = viewerModel(host2, tableOf([yours], [{ ...seat, battlefield: [[{ ...seat.battlefield[0][0],
    cards: [{ ...seat.battlefield[0][0].cards[0], attachments: [{ ...mine, seat: "player" }] }] }]] }]));
  for (const v of [view, view2]) {
    const tucked = v.model.battlefield[0][0].cards[0].attachments[0];
    assert.equal(tucked.hiddenFace, undefined, "their card on your creature: no hidden face, chip or preview");
    assert.equal(v.actable("their-aura"), false);
    assert.equal(v.actable("bear"), true);
  }
  const kept = view2.model.opponents[0].battlefield[0][0].cards[0].attachments[0];
  assert.equal(kept.hiddenFace.name, "My Morph", "your card on their creature stays yours to see");
  assert.equal(view2.actable("my-aura"), true);
  assert.equal(view2.actable("ogre"), false);
});

test("a payload mixing cards the viewer may and may not act on is refused, and a move carries only the viewer's", () => {
  const calls = [], host = { ...hostAdapter(calls), canAct: (id) => id !== "opponent:1" };
  const view = viewerModel(host, tableOf([{ id: "bear", face: { name: "Bear" } }],
    [{ id: "opponent:1", name: "Opponent 1", life: 40, counters: [], damage: [], designations: [], cards: [{ id: "ogre", face: { name: "Ogre" } }] }]));
  const guarded = guardAdapter(host, view.actable);
  assert.equal(guarded.canDrop(["bear", "ogre"], { zone: "graveyard" }), false);
  assert.equal(guarded.canDrop(["bear"], { zone: "graveyard" }), true);
  assert.deepEqual(guarded.menu({ id: "bear", ids: ["bear", "ogre"], group: ["bear"], zone: "battlefield" }), [], "a selection reaching across opens no menu");
  // Second guard: a forged payload loses the cards the viewer may not act on.
  guarded.move(["bear", "ogre"], { zone: "graveyard" });
  guarded.adjustCounter(["ogre", "bear"], "p1p1", 1);
  guarded.move(["ogre"], { zone: "graveyard" });
  assert.deepEqual(calls, [["move", ["bear"], undefined], ["counter", ["bear"]]]);
});
test("Space takes the prompt's primary action only inside the table, bare and with no dialog open", async () => {
  const { takesPrimaryKey } = await import("../src/prompt-key.ts");
  const doc = { open: false, querySelector: (q) => (q === "dialog[open]" && doc.open ? {} : null) };
  const el = (inside, control = false, wraps = false, tabIndex = 0) => ({ closest: () => (control ? {} : null), contains: () => wraps, inside, tabIndex });
  const main = { contains: (t) => t.tabIndex !== undefined };
  const scope = { ownerDocument: doc, isConnected: true, contains: (t) => !!t.inside, closest: () => main, querySelector: () => null };
  const press = (target, extra = {}) => ({ key: " ", repeat: false, defaultPrevented: false, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, target, ...extra });
  assert.equal(takesPrimaryKey(press(el(true)), scope), true);
  assert.equal(takesPrimaryKey(press(el(false)), scope), false, "focus elsewhere on the page");
  assert.equal(takesPrimaryKey(press(el(false, false, true)), scope), true, "focus around the table: the body, or a route's focused main");
  assert.equal(takesPrimaryKey(press(el(false, false, false, -1)), scope), true, "a route's focused heading beside the table");
  assert.equal(takesPrimaryKey(press(el(true, true)), scope), false, "a button or field answers Space itself");
  for (const mod of ["shiftKey", "altKey", "ctrlKey", "metaKey", "repeat", "defaultPrevented"])
    assert.equal(takesPrimaryKey(press(el(true), { [mod]: true }), scope), false, mod);
  assert.equal(takesPrimaryKey(press(el(true), { key: "Enter" }), scope), false);
  assert.equal(takesPrimaryKey(press(el(true)), null), false);
  doc.open = true;
  assert.equal(takesPrimaryKey(press(el(true)), scope), false, "a native host dialog is open");
});
test("an effect finds the board that shows its cards, a pile's too", () => {
  const fx = (id, ends, endsLabel, more = {}) => ({ id, text: id, source: { name: "S" }, ends, endsLabel, duration: endsLabel, ...more });
  const lane = (...cards) => [{ key: "l", cards }];
  const model = { player: { id: "seat:0" }, battlefield: [lane(card("mine", [card("aura")]))], opponents: [
    { id: "seat:1", battlefield: [lane(card("theirs"))], piles: [{ top: card("gone") }] }, { id: "seat:2", battlefield: [lane()], out: true }, { id: "seat:3" }] };
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { cards: ["theirs"] })), "seat:1");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { cards: ["aura"] })), null);
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { source: { name: "S", id: "theirs" } })), "seat:1");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { source: { name: "S", id: "gone" } })), "seat:1", "a source in an opponent's pile");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { seats: ["seat:2", "seat:1"] })), "seat:1");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { seats: ["seat:0"] })), null);
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { seats: ["seat:3"] })), undefined);
});
test("a commander's short name is each partner's name before its first comma", () => {
  assert.equal(commanderShort("Thrasios, Triton Hero & Tymna the Teacher"), "Thrasios & Tymna the Teacher");
});
test("mana symbols read as words in accessible names, never braces", () => {
  assert.equal(spokenMana("{3}{B}, −{2} from Price of Fame, {1}{B}"), "3 generic, black, −2 generic from Price of Fame, 1 generic, black");
  assert.equal(spokenMana("({T}: Add {G/W} or {B/P}.)"), "(tap: Add green or white or black or 2 life.)");
});
