import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards, handCard, RATIO, seatTarget } from "../src/play-fit.ts";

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

test("the hand is never larger than the base card; past eight it overlaps 35%, then scrolls", () => {
  assert.equal(handCard(1440, 846), 120);
  assert.ok(handCard(1280, 746) * RATIO <= 161, `${handCard(1280, 746)}`);
  for (const box of [at1280, at1440, at1920]) assert.ok(fitCards({ ...box, rows: [] }).hand <= baseCard(box.width));
  const eight = fitCards({ ...at1440, rows: [], hand: 8 });
  assert.ok(eight.handStep >= eight.hand + FIT.handGap - .01 && !eight.handScroll);
  const twelve = fitCards({ ...at1440, rows: [], hand: 12 });
  assert.ok(Math.abs(twelve.handStep - twelve.hand * .65) < .01 && !twelve.handScroll);
  assert.ok(fitCards({ ...at1440, rows: [], hand: 40 }).handScroll);
});

test("the opening hand fills the board's width in one row, fits with its choice and clearly outsizes the hand in play", () => {
  for (const box of [at1280, at1440, at1920]) {
    const opening = fitCards({ ...box, rows: [], opening: true });
    const board = box.width - FIT.pad * 3 - FIT.rail, span = opening.hand * 7 + FIT.openingGap * 6;
    assert.ok(span / board > .97 && span / board <= 1, `${box.width}: ${span / board}`);
    assert.ok(opening.hand * RATIO + FIT.promptRoom + FIT.pad * 2 <= box.height);
    assert.ok(opening.hand >= fitCards({ ...box, rows: [] }).hand * 1.25, `${box.width}: ${opening.hand}`);
    assert.equal(opening.handStep, opening.hand + FIT.openingGap);
  }
});

test("seat cards are about 68px at 1440 and 90px at 1920, larger for a lone seat, a step smaller on short windows, and shrink only when a seat overflows", () => {
  assert.equal(seatTarget(1440, 3), 68);
  assert.equal(seatTarget(1920, 3), 90);
  assert.equal(seatTarget(1440, 3, at1440.height), 54);
  assert.equal(seatTarget(1920, 3, at1920.height), 90);
  assert.ok(seatTarget(1440, 1) > seatTarget(1440, 2));
  const empty = { lane: lane(0), open: false };
  const open = (slots) => ({ lane: lane(slots), open: true });
  for (const box of [at1280, at1440, at1920]) {
    const target = seatTarget(box.width, 3, box.height);
    // Collapsed seats cost one strip and share the band's width equally.
    const strips = fitCards({ ...box, rows: small, seats: [empty, empty, empty] });
    assert.deepEqual(strips.seatCards, [target, target, target]);
    const band = box.width - FIT.pad * 3 - FIT.rail;
    const filled = strips.seatWidths.reduce((a, b) => a + b, 0) + 2 * FIT.seatGap;
    assert.ok(strips.seatWidths.every((w) => w === strips.seatWidths[0]) && filled <= band && filled > band - 4, `${strips.seatWidths}`);
    // A small board leaves the seat cards at their target.
    const sparse = fitCards({ ...box, rows: [[lane(2)], [], [lane(4)]], seats: [open(2), empty, open(1)] });
    assert.deepEqual(sparse.seatCards, [target, target, target], `${box.width}`);
    // A crowded board keeps the player's cards as large as the smallest seat cards allow.
    const busy = fitCards({ ...box, rows: crowded, seats: [open(4), open(3), open(5)] });
    const least = fitCards({ ...box, rows: crowded, seats: [] });
    assert.ok(busy.seatCards.every((card) => card >= FIT.seatMin) && busy.card <= least.card, `${box.width}: ${busy.seatCards} ${busy.card}`);
  }
  // A lone seat fills the band; the width shows more cards, not larger ones.
  const lone = fitCards({ ...at1920, rows: small, seats: [open(3)] });
  assert.ok(lone.seatCards[0] > seatTarget(1920, 3) && lone.seatCards[0] <= seatTarget(1920, 1) && lone.seatWidths[0] > 1500, `${lone.seatCards} ${lone.seatWidths}`);
  // A long lane narrows only its own cards; the other seats keep theirs.
  const long = fitCards({ ...at1440, rows: [[lane(2)], [], [lane(4)]], seats: [open(14), open(2), empty] });
  const short = seatTarget(1440, 3, at1440.height);
  assert.ok(long.seatCards[0] < short && long.seatCards[1] === short, `${long.seatCards}`);
  // Five narrow seats overlap a long lane instead of growing the band.
  const five = fitCards({ ...at1280, rows: small, seats: [open(20), empty, empty, empty, empty] });
  assert.ok(five.seatGaps[0] < 0 && five.seatGaps.slice(1).every((gap) => gap === FIT.slotGap), `${five.seatGaps}`);
});

test("a defeated seat is a pill whose width goes to the live seats", () => {
  const open = (slots) => ({ lane: lane(slots), open: true });
  const all = fitCards({ ...at1280, rows: small, seats: [open(12), open(12), open(12)] });
  const two = fitCards({ ...at1280, rows: small, seats: [open(12), { ...open(12), out: true }, open(12)] });
  assert.equal(two.seatWidths[1], FIT.seatPill);
  assert.ok(two.seatWidths[0] > all.seatWidths[0], `${two.seatWidths} ${all.seatWidths}`);
});

test("a stack's edges count in its row's height, so the land row stays inside the field", () => {
  const plain = [[lane(6, 1)], [lane(3)], [lane(8, 2)]];
  const stacked = [[lane(6, 1)], [lane(3)], [{ ...lane(8, 2), stacked: 1 }]];
  for (const box of [at1280, at1440, at1920]) {
    const height = box.height - 200; // tight enough that the field height binds
    const a = fitCards({ ...box, height, rows: plain }).card, b = fitCards({ ...box, height, rows: stacked }).card;
    assert.ok(a < baseCard(box.width) && b < a, `${box.width}: ${a} ${b}`);
  }
});

test("a board that overflows at the smallest cards takes the seats down to theirs", () => {
  const open = (slots) => ({ lane: lane(slots), open: true });
  const board = [[lane(12, 2, 2)], [lane(8, 0, 1)], [{ ...lane(14, 4), stacked: 1 }]];
  const packed = fitCards({ ...at1280, height: 560, rows: board, seats: [open(4), open(3), open(5)] });
  assert.equal(packed.card, FIT.min);
  assert.ok(packed.seatCards.every((card) => card === FIT.seatMin), `${packed.seatCards}`);
});

test("a seat never narrows past its life controls and menu; seats that cannot all keep that wrap", () => {
  const open = (slots) => ({ lane: lane(slots), open: true });
  const out = { lane: lane(0), open: false, out: true };
  // Four defeated pills and one live seat on narrowing bands (a drawer open at 1280).
  for (const width of [1280, 1040, 890, 800]) {
    const fit = fitCards({ ...at1280, width, rows: small, seats: [out, out, out, out, open(6)] });
    const band = width - FIT.pad * 3 - FIT.rail;
    assert.ok(fit.seatWidths.every((w) => w > 0), `${width}: ${fit.seatWidths}`);
    assert.ok(fit.seatWidths[4] >= FIT.seatFloor, `${width}: ${fit.seatWidths}`);
    // Broken into rows as the band's flex wrap breaks them, each row fits, so
    // the page never scrolls sideways.
    const rows = [];
    for (const w of fit.seatWidths) {
      const last = rows.at(-1);
      if (last !== undefined && last + FIT.seatGap + w <= band + .5) rows[rows.length - 1] = last + FIT.seatGap + w;
      else rows.push(w);
    }
    assert.ok(rows.every((row) => row <= band + .5), `${width}: ${fit.seatWidths} ${rows}`);
    if (width <= 890) assert.ok(rows.length > 1, `${width}: ${rows}`);
  }
});
