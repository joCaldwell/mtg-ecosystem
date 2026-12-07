import assert from "node:assert/strict";
import test from "node:test";
import { attachmentTree, bandSeats, effectBoard, groupEffects, markGroups, candidateCount, decodeHandles, encodeHandles, fitLane, groupCards, guardAdapter, tappedParts, liveSelection, readOnlyAdapter, viewerModel } from "../src/play-model.ts";

const card = (id, attachments = []) => ({ id, face: { name: id }, attachments });

test("an attachment chain tucks every link under the host", () => {
  // A attached to B, B attached to C: C hosts B, B hosts A.
  const c = card("C", [card("B", [card("A")]), card("D")]);
  assert.deepEqual(attachmentTree(c).map(({ id }) => id), ["B", "A", "D"]);
});

test("slot handles survive spaces and other separators", () => {
  const ids = ["plain", "with space", "a%20b", "ü"];
  assert.deepEqual(decodeHandles(encodeHandles(ids)), ids);
  assert.deepEqual(decodeHandles(undefined), []);
});

test("a chip counts the host's candidates on its board, attachments included", () => {
  const offered = new Set(["B", "A", "x"]);
  const host = { candidate(id) { return offered.has(id) ? { label: "Target", picked: id === "A" } : null; } };
  const cards = [card("C", [card("B", [card("A")]), card("D")]), card("E")];
  assert.equal(candidateCount(cards, host), 2);
  assert.equal(candidateCount(cards, {}), 0);
  assert.equal(candidateCount([], host), 0);
  // A card holding two of the host's choices, such as two triggers of one permanent, counts both.
  const two = { candidate(id) { return id === "E" ? { label: "2 choices", count: 2 } : null; } };
  assert.equal(candidateCount(cards, two), 2);
  // A quiet offer, such as a land that only taps for mana, is not counted.
  const quiet = { candidate(id) { return id === "E" ? { label: "Activate mana ability", quiet: true } : id === "D" ? { label: "Activate" } : null; } };
  assert.equal(candidateCount(cards, quiet), 1);
});

test("every chip carries its board's permanents, the viewer's own too, so each can count its candidates", () => {
  const lane = (id, cards) => ({ id, label: id, cards });
  const seat = (id, cards) => ({ id, name: id, life: 40, counters: [], damage: [], designations: [], cards, battlefield: [[lane(`${id}:l`, cards)]] });
  const model = {
    player: { id: "me", name: "Me", life: 40, counters: [], designations: [], zones: [] },
    opponents: [seat("o1", [card("x")]), seat("o2", [])],
    battlefield: [[lane("front", [card("m1"), card("m2")])], [lane("lands", [card("m3")])]],
    hand: { id: "hand", label: "Hand", cards: [] }, piles: [],
  };
  const band = bandSeats(model, "o1");
  assert.deepEqual(band.map(({ seat, shown }) => [seat.id, shown, seat.cards.map(({ id }) => id)]),
    [["me", false, ["m1", "m2", "m3"]], ["o1", true, ["x"]], ["o2", false, []]]);
  assert.deepEqual(bandSeats(model, undefined, true).map(({ seat }) => seat.id), ["me"]);
});

test("a stack split between seats counts each seat's attackers", () => {
  const attack = (n) => ({ seat: `seat:${n}`, short: `→ ${n}`, label: `Attacking Opponent ${n}`, tone: n });
  const hawk = (id, n) => ({ id, face: { name: "Hawk" }, stackKey: "hawk", attack: n ? attack(n) : null });
  const [group] = groupCards([hawk("a", 3), hawk("b", 1), hawk("c", 1)]);
  assert.deepEqual(group.ids, ["a", "b", "c"]);
  assert.deepEqual(group.attacks.map(({ attack: a, count }) => [a.seat, count]), [["seat:1", 2], ["seat:3", 1]]);
  assert.deepEqual(groupCards([hawk("d", 0)])[0].attacks, []);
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
  // The slot is a tapped card wide, with a stack's edges.
  assert.deepEqual(fitLane(cards), { slots: 2, tapped: 1, tucked: 0, attached: 0, stacked: 1 });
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

test("a seat the viewer may not act for shows read-only: public faces, no drag, drop, menu or edit", () => {
  const secret = { name: "Secret Commander" };
  const hidden = { id: "fd", face: { name: "Face-down 1" }, faceDown: true, hiddenFace: secret,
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

test("a pile of a seat the viewer may not act for keeps no drag handle", () => {
  const host = { ...hostAdapter([]), canAct: (id) => id !== "opponent:1" };
  const library = { id: "library", label: "Library", count: 3, dragId: "top-card" };
  const theirs = viewerModel(host, { ...tableOf([], []), piles: [{ ...library, seat: "opponent:1" }] });
  assert.equal(theirs.model.piles[0].dragId, null);
  assert.equal(theirs.actable("top-card"), false);
  const mine = viewerModel(host, { ...tableOf([], []), piles: [library] });
  assert.equal(mine.model.piles[0].dragId, "top-card");
  assert.ok(mine.actable("top-card"));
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

test("a selected permanent whose control changes leaves the selection without a new click", () => {
  const host = { ...hostAdapter([]), canAct: (id) => id !== "opponent:1" };
  const seat = (cards) => ({ id: "opponent:1", name: "Opponent 1", life: 40, counters: [], damage: [], designations: [],
    cards: [], battlefield: [[{ id: "creatures", label: "Creatures", cards }]] });
  const before = viewerModel(host, tableOf([card("bear"), card("ogre")], [seat([])]));
  const selected = new Set(["bear", "ogre"]);
  assert.equal(liveSelection(selected, before.actable), selected, "nothing changed: the same selection");
  // The bear now sits under the other seat's control.
  const after = viewerModel(host, tableOf([card("ogre")], [seat([card("bear")])]));
  assert.deepEqual([...liveSelection(selected, after.actable)], ["ogre"]);
  // Permission alone changing prunes the same way: the seat stops being the viewer's.
  const shared = viewerModel({ ...host, canAct: () => true }, tableOf([card("ogre")], [seat([card("bear")])]));
  assert.equal(liveSelection(selected, shared.actable), selected);
  assert.deepEqual([...liveSelection(selected, after.actable)], ["ogre"]);
});

test("the host's candidates stay choosable on read-only and guarded views", () => {
  const chosen = [];
  const host = {
    canAct: (seat) => seat === "me", activate: () => false, menu: () => [], canDrag: () => true, move: () => {},
    candidate: (id) => (id === "theirs" ? { label: "Target" } : null),
    choose: (id) => chosen.push(id),
  };
  const model = { player: { name: "Me", life: 40, counters: [], designations: [], zones: [] }, battlefield: [], hand: { id: "hand", label: "Hand", cards: [] }, piles: [],
    opponents: [{ id: "them", name: "Them", life: 40, counters: [], damage: [], designations: [], cards: [{ id: "theirs", face: { name: "Bear" } }] }] };
  const view = viewerModel(host, model);
  const guarded = guardAdapter(host, view.actable);
  assert.equal(view.actable("theirs"), false);
  assert.equal(guarded.activate("theirs", "battlefield", "click", true), true);
  assert.deepEqual(guarded.candidate("theirs"), { label: "Target" });
  guarded.choose("theirs");
  const ro = readOnlyAdapter(host);
  assert.deepEqual(ro.candidate("theirs"), { label: "Target" });
  ro.choose("theirs");
  assert.deepEqual(chosen, ["theirs", "theirs"]);
  assert.equal(readOnlyAdapter({ activate: () => false, menu: () => [], canDrag: () => false, move: () => {} }).candidate, undefined);
});

test("Space takes the prompt's primary action only inside the table, bare and with no dialog open", async () => {
  const { takesPrimaryKey } = await import("../src/prompt-key.ts");
  const doc = { open: false, querySelector: (q) => (q === "dialog[open]" && doc.open ? {} : null) };
  const el = (inside, control = false) => ({ closest: () => (control ? {} : null), inside });
  const scope = { ownerDocument: doc, contains: (t) => !!t.inside };
  const press = (target, extra = {}) => ({ key: " ", repeat: false, defaultPrevented: false, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, target, ...extra });
  assert.equal(takesPrimaryKey(press(el(true)), scope), true);
  assert.equal(takesPrimaryKey(press(el(false)), scope), false, "focus elsewhere on the page, such as body scrolling");
  assert.equal(takesPrimaryKey(press(el(true, true)), scope), false, "a button or field answers Space itself");
  for (const mod of ["shiftKey", "altKey", "ctrlKey", "metaKey", "repeat", "defaultPrevented"])
    assert.equal(takesPrimaryKey(press(el(true), { [mod]: true }), scope), false, mod);
  assert.equal(takesPrimaryKey(press(el(true), { key: "Enter" }), scope), false);
  assert.equal(takesPrimaryKey(press(el(true)), null), false);
  doc.open = true;
  assert.equal(takesPrimaryKey(press(el(true)), scope), false, "a native host dialog is open");
});

test("exact string amounts count as zero only when they are zero", async () => {
  const { amountIsZero } = await import("../src/play-model.ts");
  assert.deepEqual([undefined, 0, "0", 1, "9007199254740993", "-1"].map(amountIsZero), [true, true, true, false, false, false]);
});

test("effects group by when they end, in a fixed order, and find the board that shows them", () => {
  const fx = (id, ends, endsLabel, more = {}) => ({ id, text: id, source: { name: "S" }, ends, endsLabel, duration: endsLabel, ...more });
  const groups = groupEffects([fx("a", "ongoing", "Ongoing"), fx("b", "turn", "This turn"), fx("c", "until", "Until your next turn"),
    fx("d", "turn", "This turn"), fx("e", "turn", "Until end of turn 6")]);
  assert.deepEqual(groups.map(({ label, effects }) => [label, effects.map(({ id }) => id)]),
    [["This turn", ["b", "d"]], ["Until end of turn 6", ["e"]], ["Until your next turn", ["c"]], ["Ongoing", ["a"]]]);
  const lane = (...cards) => [{ key: "l", cards }];
  const model = { player: { id: "seat:0" }, battlefield: [lane(card("mine", [card("aura")]))], opponents: [
    { id: "seat:1", battlefield: [lane(card("theirs"))] }, { id: "seat:2", battlefield: [lane()], out: true }, { id: "seat:3" }] };
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { cards: ["theirs"] })), "seat:1");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { cards: ["aura"] })), null);
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { source: { name: "S", id: "theirs" } })), "seat:1");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { seats: ["seat:2", "seat:1"] })), "seat:1");
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { seats: ["seat:0"] })), null);
  assert.equal(effectBoard(model, fx("x", "turn", "This turn", { seats: ["seat:3"] })), undefined);
});

test("effect marks group by glyph and tone in first-seen order", () => {
  const fx = (id, mark) => ({ id, text: id, source: { name: "S" }, ends: "turn", endsLabel: "This turn", duration: "this turn", ...(mark ? { mark } : {}) });
  const up = { icon: "up", tone: "good" }, lock = { icon: "lock", tone: "bad" };
  const groups = markGroups([fx("a", up), fx("b", lock), fx("c", up), fx("d")]);
  assert.deepEqual(groups.map((g) => [g.key, g.effects.map((e) => e.id)]), [["up:good", ["a", "c"]], ["lock:bad", ["b"]], ["more:neutral", ["d"]]]);
});
