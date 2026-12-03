import assert from "node:assert/strict";
import test from "node:test";
import { FIT, fitCards } from "../src/play-fit.ts";

const lane = (slots, tapped = 0, tucked = 0) => ({ slots, tapped, tucked });
const box = { width: 1440, height: 780, hand: 7, handShow: .72, piles: [true, false, false, false] };

test("a small board grows cards toward the cap", () => {
  const small = fitCards({ ...box, rows: [[lane(2)], [lane(2)]] });
  assert.ok(small.card > 140, `card ${small.card}`);
  assert.ok(small.card <= FIT.max);
});

test("a big board shrinks cards and keeps the hand inside the field", () => {
  const small = fitCards({ ...box, rows: [[lane(3)], [lane(3)]] });
  const big = fitCards({ ...box, rows: [[lane(9, 2), lane(4)], [lane(12, 5, 2)]], hand: 12 });
  assert.ok(big.card < small.card);
  assert.ok(big.hand <= big.card);
  assert.ok(big.card >= FIT.min);
});
