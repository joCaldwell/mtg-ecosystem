import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards, handCard, RATIO } from "../src/play-fit.ts";

const lane = (slots, tapped = 0, tucked = 0, attached = tucked) => ({ slots, tapped, tucked, attached });
// Layout boxes of 1280x800, 1440x900 and 1920x1080 windows under the app header.
const at1280 = { width: 1280, height: 746, hand: 7, opening: false };
const at1440 = { width: 1440, height: 846, hand: 7, opening: false };
const at1920 = { width: 1920, height: 1026, hand: 7, opening: false };
// Creatures, other permanents, lands.
const small = [[lane(3, 1, 1)], [lane(2)], [lane(3, 1)]];
const crowded = [[lane(8, 2, 1)], [lane(6, 0, 1, 2)], [lane(10, 3)]];

test("a small board keeps the base size and leaves room", () => {
  assert.equal(baseCard(1440), 120);
  assert.equal(baseCard(1920), 140);
  assert.equal(fitCards({ ...at1440, rows: small }).card, 120);
  assert.equal(fitCards({ ...at1920, rows: small }).card, 140);
  assert.deepEqual(fitCards({ ...at1440, rows: small }).gaps, [[FIT.slotGap], [FIT.slotGap], [FIT.slotGap]]);
});

test("a crowded board shrinks smoothly, then overlaps only below the minimum", () => {
  const busy = fitCards({ ...at1440, rows: crowded });
  assert.ok(busy.card < 120 && busy.card >= FIT.min, `card ${busy.card}`);
  assert.ok(busy.gaps.flat().every((gap) => gap === FIT.slotGap));
  const packed = fitCards({ ...at1280, rows: [[lane(30, 6)], [lane(10)], [lane(20, 8)]] });
  assert.equal(packed.card, FIT.min);
  const [creatures] = packed.gaps[0];
  assert.ok(creatures < 0 && creatures >= -FIT.min * (1 - FIT.overlapShown), `gap ${creatures}`);
});

test("up to seven hand cards sit side by side; more overlap, then scroll", () => {
  assert.equal(handCard(1440), 150);
  const seven = fitCards({ ...at1440, rows: [] });
  assert.ok(seven.handStep >= seven.hand + FIT.handGap - .01 && !seven.handScroll);
  assert.ok(seven.hand <= 150);
  const twelve = fitCards({ ...at1440, rows: [], hand: 12 });
  assert.ok(twelve.handStep < twelve.hand && !twelve.handScroll);
  assert.ok(fitCards({ ...at1440, rows: [], hand: 40 }).handScroll);
});

test("the opening hand spans about 85% of the board and fits with its choice", () => {
  for (const box of [at1280, at1440, at1920]) {
    const opening = fitCards({ ...box, rows: [], opening: true });
    const board = box.width - FIT.pad * 3 - FIT.rail, span = opening.hand * 7 + FIT.openingGap * 6;
    assert.ok(span / board > .8 && span / board <= .86, `${box.width}: ${span / board}`);
    assert.ok(opening.hand * RATIO + FIT.promptRoom + FIT.pad * 2 <= box.height);
    assert.equal(opening.handStep, opening.hand + FIT.openingGap);
  }
});
