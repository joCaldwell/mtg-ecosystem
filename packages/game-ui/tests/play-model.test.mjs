import assert from "node:assert/strict";
import test from "node:test";
import { attachmentTree, decodeHandles, encodeHandles, groupCards, liveSeatChoices, seatOpen } from "../src/play-model.ts";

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

test("a seat collapses while empty and opens with permanents until the player chooses", () => {
  assert.equal(seatOpen(true, undefined), false);
  assert.equal(seatOpen(false, undefined), true);
  // Expanded by hand while empty, then given a permanent: back to the default.
  assert.equal(seatOpen(true, { open: true, empty: true }), true);
  assert.equal(seatOpen(false, { open: true, empty: true }), true);
  // Collapsed by hand with permanents stays collapsed while it has some…
  assert.equal(seatOpen(false, { open: false, empty: false }), false);
  // …and the choice lapses once it loses its last.
  assert.equal(seatOpen(true, { open: false, empty: false }), false);
  assert.equal(seatOpen(true, { open: true, empty: false }), false);
});

test("a seat's old collapse choice never comes back after its occupancy changes", () => {
  const collapsed = new Map([["seat:1", { open: false, empty: false }]]);
  // Still holding permanents: the choice stands and the map is unchanged.
  assert.equal(liveSeatChoices(collapsed, [{ id: "seat:1", cards: [1] }]), collapsed);
  // Loses its last permanent: the choice is forgotten…
  const emptied = liveSeatChoices(collapsed, [{ id: "seat:1", cards: [] }]);
  assert.equal(emptied.has("seat:1"), false);
  // …so a new permanent opens it again instead of reviving the old collapse.
  assert.equal(seatOpen(false, emptied.get("seat:1")), true);
});

test("a stack split between seats counts each seat's attackers", () => {
  const attack = (n) => ({ seat: `seat:${n}`, short: `→ ${n}`, label: `Attacking Opponent ${n}`, tone: n });
  const hawk = (id, n) => ({ id, face: { name: "Hawk" }, stackKey: "hawk", attack: n ? attack(n) : null });
  const [group] = groupCards([hawk("a", 3), hawk("b", 1), hawk("c", 1)]);
  assert.deepEqual(group.ids, ["a", "b", "c"]);
  assert.deepEqual(group.attacks.map(({ attack: a, count }) => [a.seat, count]), [["seat:1", 2], ["seat:3", 1]]);
  assert.deepEqual(groupCards([hawk("d", 0)])[0].attacks, []);
});
