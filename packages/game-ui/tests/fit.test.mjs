import assert from "node:assert/strict";
import test from "node:test";
import { FIT, fitCards, fitMat } from "../src/play-fit.ts";

const lane = (slots, tapped = 0, tucked = 0, attached = tucked) => ({ slots, tapped, tucked, attached });
// Layout boxes of 1280x800, 1440x900 and 1920x1080 windows under the app header.
const boxes = [[1280, 746], [1440, 846], [1920, 1026]].map(([width, height]) => ({ width, height, hand: 7, opening: false }));

test("a card entering an empty row resizes nothing", () => {
  const lone = [[lane(1)], [lane(0)], [lane(0)]];
  for (const box of boxes) for (const rowSetting of [2, 3]) {
    const one = fitCards({ ...box, rows: lone, rowSetting });
    // A card in every row, or the back rows only: the same size.
    for (const rows of [[[lane(1)], [lane(1)], [lane(1)]], [[lane(0)], [lane(0)], [lane(1)]]])
      assert.equal(fitCards({ ...box, rows, rowSetting }).card, one.card, `${box.width} ${rowSetting}`);
  }
});

test("a drawer beside the board keeps the hand's size", () => {
  const rows = [[lane(8, 2, 1)], [lane(6, 0, 1, 2)], [lane(10, 3)]];
  const box = { width: 1024, height: 668, hand: 9, opening: false, rows };
  assert.equal(fitCards({ ...box, width: 1024 - 308, handWidth: 1024 }).hand, fitCards(box).hand);
});

test("a prompt moves no seat and resizes no hand card", () => {
  const box = { ...boxes[0], rows: [[lane(4)], [lane(2)], [lane(5)]], seats: [{}, {}, {}, {}], rowSetting: 3 };
  const without = fitCards(box), prompted = fitCards({ ...box, prompt: 96 });
  assert.deepEqual(prompted.seatWidths, without.seatWidths);
  assert.equal(prompted.hand, without.hand);
});

test("a hand grown for a large window gives way to a crowded board", () => {
  const rows = [[lane(10, 2, 4, 5)], [lane(7)], [lane(9, 3)]], table = { rows: 3, tucked: 4 };
  const box = { width: 2560, height: 1310, hand: 7, opening: false, rows };
  const crowded = fitCards({ ...box, table }), roomy = fitCards({ ...box, height: 1970, table });
  assert.ok(crowded.hand < roomy.hand);
});

test("a chosen Gallery card size stays", async () => {
  const { galleryDisplay } = await import("../src/gallery-display.ts");
  assert.equal(galleryDisplay({ view: "grid", cardSize: 6 }).cardSize, 6);
  assert.equal(galleryDisplay(null).cardSize, null);
});

test("a menu opened from the decision bar stays put", async () => {
  const { placeFloat } = await import("../src/float-place.ts");
  const size = { width: 300, height: 260 }, view = { width: 1024, height: 768 }, bar = { left: 200, top: 560, right: 820, bottom: 610 };
  const button = { left: 300, right: 380, top: 570, bottom: 600 };
  assert.deepEqual(placeFloat(button, size, view, "above", bar), placeFloat(button, size, view, "above"));
});

test("a crowded front row shrinks its cards before it wraps", () => {
  // Rise of the Dark Realms' 19 piles at 1024 with a drawer open.
  const rows = [[lane(19)], [lane(5)], [lane(4)]];
  assert.ok(!fitCards({ width: 1024 - 308, handWidth: 1024, height: 668, hand: 7, opening: false, rows }).wraps.some(Boolean));
});

test("in Panorama an attacker stays in view while the cards beside it give way", () => {
  // Three tapped attackers, one that stays untapped, and two cards at home, in a third of a 1920 window.
  const creatures = { ...lane(6, 3), afterTapped: 3, attackerJoins: 3 * 1.396 + 1 }, lands = lane(3, 1);
  const { card, gaps, attackerGaps } = fitMat([[creatures], [lands]], 440, 250, "auto", true);
  assert.ok(card >= FIT.least && gaps[0][0] >= -card * (1 - FIT.besideShown) - 1 && gaps[0][0] < attackerGaps[0][0] && attackerGaps[0][0] >= -card * (1 - FIT.attackerShown), `${card} ${gaps[0][0]} ${attackerGaps[0][0]}`);
});
