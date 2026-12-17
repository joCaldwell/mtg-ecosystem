import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards, handCard, peek, RATIO } from "../src/play-fit.ts";

const lane = (slots, tapped = 0, tucked = 0, attached = tucked) => ({ slots, tapped, tucked, attached });
// Layout boxes of 1280x800, 1440x900 and 1920x1080 windows under the app header.
const at1280 = { width: 1280, height: 746, hand: 7, opening: false };
const at1440 = { width: 1440, height: 846, hand: 7, opening: false };
const at1920 = { width: 1920, height: 1026, hand: 7, opening: false };
// Creatures, other permanents, lands.
const small = [[lane(3, 1, 1)], [lane(2)], [lane(3, 1)]];
const crowded = [[lane(8, 2, 1)], [lane(6, 0, 1, 2)], [lane(10, 3)]];
// A live chip and a defeated seat's pill.
const live = {}, out = { out: true };

test("a small board keeps the base size and leaves room", () => {
  const plain = [[lane(3, 1)], [lane(2)], [lane(3, 1)]];
  assert.equal(fitCards({ ...at1440, rows: plain }).card, 120);
  assert.equal(fitCards({ ...at1920, rows: plain }).card, 140);
  assert.deepEqual(fitCards({ ...at1440, rows: small }).gaps, [[FIT.slotGap], [FIT.slotGap], [FIT.slotGap]]);
});

// The board's height under the hand, as the rows share it.
const boardHeight = (box, fit) => box.height - FIT.pad - FIT.fieldTop - FIT.inset - FIT.shelf - FIT.rowGap - fit.hand * RATIO;

test("the rows split the board evenly, so a card entering an empty row resizes nothing", () => {
  const lone = [[lane(1)], [lane(0)], [lane(0)]];
  for (const box of [at1280, at1440, at1920]) {
    for (const rowSetting of [2, 3]) {
      const one = fitCards({ ...box, rows: lone, rowSetting });
      // A card in every row, or the back rows only: the same size.
      for (const rows of [[[lane(1)], [lane(1)], [lane(1)]], [[lane(0)], [lane(0)], [lane(1)]]])
        assert.equal(fitCards({ ...box, rows, rowSetting }).card, one.card, `${box.width} ${rowSetting}`);
      // A lone card is as large as its row's share holds, up to the base.
      const share = (boardHeight(box, one) - FIT.rowGap * (rowSetting - 1)) / rowSetting;
      assert.equal(one.card, Math.min(baseCard(box.width), Math.floor((share - FIT.laneBlock) / RATIO)), `${box.width} ${rowSetting}`);
    }
  }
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

test("a drawer beside the board keeps the hand's size, so its row stays put, and only fans it tighter", () => {
  const box = { width: 1024, height: 668, hand: 9, opening: false, rows: crowded };
  const closed = fitCards(box), open = fitCards({ ...box, width: 1024 - 308, handWidth: 1024 });
  assert.equal(open.hand, closed.hand);
  assert.ok(open.handStep < closed.handStep && !open.handScroll);
});

test("with the drawer open at 1024, 17 permanents, mostly tapped lands, keep their joined back row on one line", () => {
  const box = { width: 1024 - 308, handWidth: 1024, height: 596, prompt: 76, hand: 7, opening: false };
  // A tapped card first in each lane; a slot after a tapped card shifts RATIO times as far.
  const back = [{ ...lane(4, 1), afterTapped: 1 }, { ...lane(7, 6), afterTapped: 6 }];
  const fit = fitCards({ ...box, rows: [[lane(6)], [back[0]], [back[1]]] });
  const [gap] = fit.gaps[1], drawn = (l) => FIT.laneInline + (l.slots - l.tapped) * fit.card
    + l.tapped * fit.card * RATIO + (l.slots - 1) * gap + l.afterTapped * gap * (RATIO - 1);
  assert.ok(fit.rows === 2 && gap < 0 && !fit.wraps[1]);
  assert.ok(drawn(back[0]) + drawn(back[1]) + FIT.laneGap <= box.width - FIT.pad * 3 - FIT.rail);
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
// The band's rows as its flex wrap breaks them, from the fitted widths.
// The peek's slot (`end`) closes the first row.
function bandRows(widths, band, end = 0) {
  const rows = [];
  let used = 0;
  widths.forEach((w, i) => {
    if (rows.length && used + FIT.seatGap + w <= band - (rows.length === 1 && end ? end + FIT.seatGap : 0) + .5) { rows.at(-1).push(i); used += FIT.seatGap + w; }
    else { rows.push([i]); used = w; }
  });
  return rows;
}

test("seats keep full floors only while they fit; otherwise compact cells share rows, and the first row ends in the stack peek", () => {
  // Four defeated pills and one live seat on narrowing tables, then seven seats on the narrowest.
  for (const [width, seats] of [...[1440, 1280, 1100, 1024].map((w) => [w, [out, out, out, out, live]]), [1024, Array(7).fill(live)]]) {
    const end = FIT.seatEnd;
    const fit = fitCards({ ...at1280, width, rows: small, seats, peek: true });
    const band = width - FIT.pad * 2 - 2 * FIT.seatGap;
    const floor = (i) => fit.seatCells ? FIT.seatCell : seats[i].out ? FIT.seatPillMin : FIT.seatFloor;
    if (!fit.seatCells) assert.ok(fit.seatWidths.every((w, i) => !seats[i].out || w <= FIT.seatPill), `${width}: ${fit.seatWidths}`);
    assert.ok(fit.seatWidths.every((w, i) => w >= floor(i)), `${width}: ${fit.seatWidths}`);
    // Every row fits, so every total shows, the first with the peek at its end.
    const rows = bandRows(fit.seatWidths, band, end);
    assert.ok(rows.every((row, r) => row.reduce((sum, i) => sum + fit.seatWidths[i], 0) + FIT.seatGap * (row.length - 1) + (r === 0 && end ? end + FIT.seatGap : 0) <= band + .5), `${width}: ${fit.seatWidths}`);
    // Compact cells share each row equally, defeated or not, so a defeat moves no seat.
    if (fit.seatCells) assert.ok(rows.every((row) => row.every((i) => fit.seatWidths[i] === fit.seatWidths[row[0]])), `${width}: ${fit.seatWidths}`);
    if (seats.length === 7) assert.deepEqual(rows.map((row) => row.length), [7]);
    // The seats that open a wrapped row are the ones the band's flex wrap breaks before.
    assert.deepEqual(fit.seatBreaks, seats.map((_, i) => rows.slice(1).some((row) => row[0] === i)), `${width}`);
  }
});
test("four full seats beside the stack peek keep a 14-character name's room, dropping life steps only where they must", () => {
  // PlaySeat.module.css: padding, total and menu take 100px; the two life steps another 72px.
  for (const width of [1024, 1100, 1440]) {
    const fit = fitCards({ ...at1280, width, rows: small, seats: Array(4).fill(live), peek: true });
    assert.ok(!fit.seatCells && fit.seatWidths.every((w) => w - (w < FIT.seatNamed ? 100 : 172) >= 100), `${width}: ${fit.seatWidths}`);
    if (width === 1440) assert.ok(fit.seatWidths.every((w) => w >= FIT.seatNamed), `${width}: ${fit.seatWidths}`);
  }
});
test("an empty lane keeps its drop height, and a full board still fits around it", () => {
  // Tall lanes, so the board's height binds: attachments and tapped cards in two rows, the middle row empty.
  const rows = [[lane(5, 1, 4)], [lane(0)], [lane(5, 1, 4)]];
  const fit = fitCards({ ...at1280, rows });
  const field = at1280.height - FIT.pad - FIT.fieldTop - FIT.inset - FIT.shelf - FIT.rowGap - fit.hand * RATIO;
  const tall = FIT.laneBlock + fit.card * RATIO + 4 * peek(fit.card);
  assert.ok(2 * tall + FIT.emptyRow + 2 * FIT.rowGap <= field, `card ${fit.card}`);
  // Without the empty row the same lanes would take a larger card: the row's room is reserved.
  assert.ok(fitCards({ ...at1280, rows: [rows[0], rows[2]] }).card > fit.card);
  // An empty board has nothing to shrink.
  assert.equal(fitCards({ ...at1440, rows: [[lane(0)], [lane(0)], [lane(0)]] }).card, baseCard(1440));
});
test("the prompt's row costs the board only its own height", () => {
  const seats = [live, live, live, live];
  const busy = [[lane(4)], [lane(2)], [lane(5)]];
  // A two-line waiting prompt, as measured.
  const without = fitCards({ ...at1280, rows: busy, seats, rowSetting: 3 });
  const prompted = fitCards({ ...at1280, rows: busy, seats, prompt: 96, rowSetting: 3 });
  assert.ok(prompted.card < without.card && prompted.card > FIT.min, `${prompted.card}`);
  // Exactly the row and its gap: the same board fits in a box that much taller.
  assert.equal(fitCards({ ...at1280, height: at1280.height + 96 + FIT.rowGap, rows: busy, seats, prompt: 96, rowSetting: 3 }).card, without.card);
  assert.deepEqual(prompted.seatWidths, without.seatWidths);
  assert.equal(prompted.hand, without.hand);
  // A tall choice the board at FIT.min cannot make room for takes the rest
  // from the hand, as far as FIT.handMin; a shorter one takes less.
  const squeezed = fitCards({ ...at1280, rows: busy, seats, prompt: 130, rowSetting: 3 });
  assert.equal(squeezed.card, FIT.min);
  assert.ok(squeezed.hand < without.hand && squeezed.hand > FIT.handMin, `${squeezed.hand}`);
  assert.ok(fitCards({ ...at1280, rows: busy, seats, prompt: 112, rowSetting: 3 }).hand > squeezed.hand);
  assert.equal(fitCards({ ...at1280, rows: busy, seats, prompt: 400, rowSetting: 3 }).hand, FIT.handMin);
  // No prompt, no row.
  assert.equal(fitCards({ ...at1440, rows: small, prompt: 0 }).card, fitCards({ ...at1440, rows: small }).card);
});

test("the Gallery's cards shrink until two whole rows fit, and a chosen size stays", async () => {
  const { fitGallerySize, galleryCols, galleryDisplay } = await import("../src/gallery-display.ts");
  // The playtester's library grid at 1024x768: 768 wide, 197 tall above the fade, 13px gaps.
  const size = fitGallerySize(768, 197, 13, 88 / 63, 90), cols = galleryCols(size);
  assert.ok(2 * (88 / 63) * (768 - (cols - 1) * 13) / cols + 13 <= 197);
  assert.ok(fitGallerySize(768, 197, 13, 88 / 63, 7) > size, "a zone of one row keeps larger cards");
  assert.equal(galleryDisplay({ view: "grid", cardSize: 6 }).cardSize, 6);
  assert.equal(galleryDisplay(null).cardSize, null);
});

test("a menu from the board or the hand stays above the decision bar, and one from the bar stays put", async () => {
  const { placeFloat } = await import("../src/float-place.ts");
  const size = { width: 300, height: 260 }, view = { width: 1024, height: 768 }, bar = { left: 200, top: 560, right: 820, bottom: 610 };
  const card = { left: 300, top: 420, right: 380, bottom: 530 };
  const hand = { ...card, top: 620, bottom: 730 }, button = { ...card, top: 570, bottom: 600 };
  for (const source of [card, hand]) assert.deepEqual(placeFloat(source, size, view, "right", bar), { left: 388, top: 292 });
  assert.deepEqual(placeFloat(button, size, view, "above", bar), placeFloat(button, size, view, "above"));
});
