import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards } from "../src/play-fit.ts";

const lane = (slots, tapped = 0, tucked = 0, attached = tucked) => ({ slots, tapped, tucked, attached });
// Layout boxes of 1440x900 and 1920x1080 windows under the app header.
const at1440 = { width: 1440, height: 846, hand: 7, opening: false };
const at1920 = { width: 1920, height: 1026, hand: 7, opening: false };
// The capture board: creatures (one tapped, one with an attachment); lands (one tapped) and an artifact.
const board = [[lane(3, 1, 1)], [lane(2, 1), lane(1)]];

test("the board takes the largest card its area allows", () => {
  const big = fitCards({ ...at1440, rows: board }), wide = fitCards({ ...at1920, rows: board });
  assert.ok(big.card >= 180, `1440 card ${big.card}`);
  assert.ok(wide.card > big.card && wide.card <= FIT.max, `1920 card ${wide.card}`);
  assert.equal(fitCards({ ...at1920, rows: [[lane(1)]] }).card, FIT.max);
});

test("a crowded board shrinks cards but not below the minimum", () => {
  const crowded = fitCards({ ...at1440, rows: [[lane(9, 2), lane(4)], [lane(12, 5, 2)]], hand: 12 });
  assert.ok(crowded.card < 150, `card ${crowded.card}`);
  assert.ok(crowded.card >= FIT.min);
});

test("up to seven hand cards sit side by side; more overlap, then scroll", () => {
  assert.equal(baseCard(1440), 150);
  const seven = fitCards({ ...at1440, rows: [] });
  assert.ok(seven.handStep >= seven.hand + FIT.handGap - .01 && !seven.handScroll);
  assert.ok(seven.hand <= 150);
  const twelve = fitCards({ ...at1440, rows: [], hand: 12 });
  assert.ok(twelve.handStep < twelve.hand && !twelve.handScroll);
  assert.ok(fitCards({ ...at1440, rows: [], hand: 40 }).handScroll);
});

test("the opening hand is large and whole", () => {
  const opening = fitCards({ ...at1440, rows: [], opening: true });
  assert.ok(opening.hand >= 160 && opening.hand <= 175, `hand ${opening.hand}`);
  assert.equal(opening.handStep, opening.hand + FIT.openingGap);
});
