import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards } from "../src/play-fit.ts";

const lane = (slots, tapped = 0, tucked = 0) => ({ slots, tapped, tucked });
// The layout box of a 1440x900 window under the app header.
const box = { width: 1440, height: 780, hand: 7, opening: false, controls: 124 };

test("a small board gets the base card for the width", () => {
  assert.equal(baseCard(1440), 150);
  assert.equal(baseCard(1920), 170);
  const small = fitCards({ ...box, rows: [[lane(2)], [lane(2)]] });
  assert.equal(small.card, 150);
});

test("a big board shrinks cards but not below the minimum", () => {
  const big = fitCards({ ...box, rows: [[lane(9, 2), lane(4)], [lane(12, 5, 2)]], hand: 12 });
  assert.ok(big.card < 150, `card ${big.card}`);
  assert.ok(big.card >= FIT.min);
});

test("up to seven hand cards sit side by side; more overlap, then scroll", () => {
  const seven = fitCards({ ...box, rows: [] });
  assert.ok(seven.handStep >= seven.hand + FIT.handGap - .01 && !seven.handScroll);
  assert.ok(seven.hand <= 150);
  const twelve = fitCards({ ...box, rows: [], hand: 12 });
  assert.ok(twelve.handStep < twelve.hand && !twelve.handScroll);
  const forty = fitCards({ ...box, rows: [], hand: 40 });
  assert.ok(forty.handScroll);
});

test("the opening hand is large and whole", () => {
  const opening = fitCards({ ...box, rows: [], opening: true, controls: 0 });
  assert.ok(opening.hand >= 160 && opening.hand <= 175, `hand ${opening.hand}`);
  assert.equal(opening.handStep, opening.hand + FIT.openingGap);
});
