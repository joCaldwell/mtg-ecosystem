import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards, handCard, joinRows, peek, RATIO } from "../src/play-fit.ts";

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
  assert.equal(baseCard(1440), 120);
  assert.equal(baseCard(1920), 140);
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

test("rows: 2 joins the back rows side by side; auto picks 2 only on a short table", () => {
  assert.deepEqual(joinRows([["creatures"], ["permanents"], ["lands"]], 2), [["creatures"], ["permanents", "lands"]]);
  assert.deepEqual(joinRows([["a"], ["b"]], 2), [["a"], ["b"]]);
  const two = fitCards({ ...at1440, rows: small, rowSetting: 2 });
  assert.equal(two.rows, 2);
  assert.deepEqual(two.gaps, [[FIT.slotGap], [FIT.slotGap, FIT.slotGap]]);
  assert.equal(fitCards({ ...at1440, rows: small, rowSetting: 3 }).rows, 3);
  // Auto: three rows on a 1440x900 window, two on a 1366x768 laptop (its
  // three rows would hold cards under FIT.readable); 1920x1080 keeps three.
  const you = [live];
  assert.equal(fitCards({ ...at1440, rows: small, seats: you }).rows, 3);
  assert.equal(fitCards({ ...at1920, rows: small, seats: you }).rows, 3);
  const laptop = { width: 1366, height: 714, hand: 7, opening: false, seats: you };
  assert.equal(fitCards({ ...laptop, rows: small }).rows, 2);
  assert.ok(fitCards({ ...laptop, rows: [[lane(1)], [lane(0)], [lane(0)]], rowSetting: 3 }).card < FIT.readable);
  // Drawing never changes it either (7 vs 8 cards in hand at 1100x742).
  const narrow = { width: 1100, height: 742, opening: false, seats: you, rows: small };
  const counts = [0, 1, 7, 8, 12, 20].map((hand) => fitCards({ ...narrow, hand }).rows);
  assert.ok(counts.every((n) => n === counts[0]), `${counts}`);
  // The cards in play and a prompt never change the count.
  for (const rows of [[[lane(0)], [lane(0)], [lane(0)]], crowded])
    for (const prompt of [0, 96]) {
      assert.equal(fitCards({ ...laptop, rows, prompt }).rows, 2);
      assert.equal(fitCards({ ...at1440, rows, prompt, seats: you }).rows, 3);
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

test("live chips are one strip each, share their row equally and cost the board only that strip", () => {
  for (const box of [at1280, at1440, at1920]) {
    const band = box.width - FIT.pad * 2 - 2 * FIT.seatGap; // the band spans the table, inside its inset
    const four = fitCards({ ...box, rows: small, seats: [live, live, live, live] });
    const filled = four.seatWidths.reduce((a, b) => a + b, 0) + 3 * FIT.seatGap;
    assert.ok(four.seatWidths.every((w) => w === four.seatWidths[0]) && filled <= band && filled > band - 4, `${four.seatWidths}`);
    // A crowded board under the band loses only the inset strip's height;
    // any card it gives up beyond that went to keeping a larger hand than
    // the shorter seatless table.
    const busy = fitCards({ ...box, rows: crowded, seats: [live, live, live, live] });
    const bare = fitCards({ ...box, rows: crowded, height: box.height - FIT.seatStrip - 2 * FIT.seatGap - FIT.rowGap - FIT.seatTop + FIT.fieldTop });
    assert.ok(busy.card <= bare.card && (busy.card === bare.card || busy.hand > bare.hand), `${box.width}: ${busy.card}/${busy.hand} ${bare.card}/${bare.hand}`);
  }
});

test("a defeated seat is a pill whose width goes to the live seats", () => {
  const all = fitCards({ ...at1280, rows: small, seats: [live, live, live] });
  const two = fitCards({ ...at1280, rows: small, seats: [live, out, live] });
  assert.equal(two.seatWidths[1], FIT.seatPill);
  assert.ok(two.seatWidths[0] > all.seatWidths[0] && two.seatWidths[0] === two.seatWidths[2], `${two.seatWidths} ${all.seatWidths}`);
});

test("a stack's edges count in its row's height, so the land row stays inside the field", () => {
  const plain = [[lane(6, 1)], [lane(3)], [lane(8, 2)]];
  const stacked = [[lane(6, 1)], [lane(3)], [{ ...lane(8, 2), stacked: 1 }]];
  for (const box of [at1280, at1440, at1920]) {
    const height = box.height - 200; // tight enough that the field height binds
    const a = fitCards({ ...box, height, rows: plain, rowSetting: 3 }).card, b = fitCards({ ...box, height, rows: stacked, rowSetting: 3 }).card;
    assert.ok(a < baseCard(box.width) && b < a, `${box.width}: ${a} ${b}`);
  }
});

// The band's rows as its flex wrap breaks them, from the fitted widths.
function bandRows(widths, band) {
  const rows = [];
  let used = 0;
  widths.forEach((w, i) => {
    if (rows.length && used + FIT.seatGap + w <= band + .5) { rows.at(-1).push(i); used += FIT.seatGap + w; }
    else { rows.push([i]); used = w; }
  });
  return rows;
}

test("a seat never narrows past its life controls and menu; seats that cannot all keep that wrap", () => {
  // Four defeated pills and one live seat on narrowing bands (a drawer open at 1280).
  for (const width of [1280, 1040, 890, 800, 640, 320]) {
    const fit = fitCards({ ...at1280, width, rows: small, seats: [out, out, out, out, live] });
    const band = width - FIT.pad * 2 - 2 * FIT.seatGap;
    assert.ok(fit.seatWidths.slice(0, 4).every((w) => w >= FIT.seatPillMin && w <= FIT.seatPill), `${width}: ${fit.seatWidths}`);
    assert.ok(fit.seatWidths[4] >= FIT.seatFloor, `${width}: ${fit.seatWidths}`);
    // Narrower than a floor, the band keeps one row that scrolls inside itself.
    assert.equal(fit.seatScroll, band < FIT.seatFloor, `${width}`);
    if (fit.seatScroll) continue;
    // Each row fits, so the page never scrolls sideways; pills narrow before
    // the live seat wraps.
    const rows = bandRows(fit.seatWidths, band);
    const widths = rows.map((row) => row.reduce((sum, i) => sum + fit.seatWidths[i], 0) + FIT.seatGap * (row.length - 1));
    assert.ok(widths.every((w) => w <= band + .5), `${width}: ${fit.seatWidths} ${widths}`);
    assert.equal(rows.length > 1, 4 * FIT.seatPillMin + FIT.seatFloor + 4 * FIT.seatGap > band, `${width}: ${rows}`);
  }
});

test("with the drawer open, the band wraps or scrolls by its seats alone, and an unwrapped band leaves the board its room", () => {
  const short = { ...at1280, width: 890 }, squat = { ...short, height: 420 }; // the log drawer takes the rest
  const band = short.width - FIT.pad * 2 - 2 * FIT.seatGap;
  const early = [[lane(1)], [], [lane(3)]];
  const cases = [
    // Four pills narrow so the live seat keeps their row: no pill-only row.
    { box: short, seats: [out, out, out, out, live], wraps: false },
    // Seats whose floors overflow one row wrap while a board still fits
    // under the wrapped band, and keep one row that scrolls on a squat table.
    { box: short, seats: [out, live, live, live, live, live], wraps: true },
    { box: short, seats: [live, live, live, live, live, live], wraps: true },
    { box: squat, seats: [out, live, live, live, live, live], wraps: false },
  ];
  for (const { box, seats, wraps } of cases) {
    // ...whichever board the field shows: the band never rewraps on a switch.
    const fits = [early, small, crowded].map((board) => fitCards({ ...box, rows: board, seats, rowSetting: 3 }));
    for (const fit of fits.slice(1)) {
      assert.deepEqual(fit.seatWidths, fits[0].seatWidths);
      assert.equal(fit.seatScroll, fits[0].seatScroll);
    }
    [early, small, crowded].forEach((board, b) => {
      const fit = fits[b];
      const rows = fit.seatScroll ? [seats.map((_, i) => i)] : bandRows(fit.seatWidths, band);
      assert.equal(rows.length > 1, wraps, `${fit.seatWidths}`);
      assert.equal(fit.seatScroll, !wraps && seats.filter((s) => !s.out).length > 1, `${fit.seatWidths}`);
      assert.ok(fit.seatWidths.every((w, i) => w >= (seats[i].out ? FIT.seatPillMin : FIT.seatFloor)), `${fit.seatWidths}`);
      if (fit.card === FIT.min) return; // a board too large even at FIT.min overlaps instead
      const seatBand = rows.length * FIT.seatStrip + FIT.seatGap * (rows.length + 1) + FIT.rowGap;
      // The rows with lanes share the board evenly: each is as tall as the tallest.
      const shown = board.filter((row) => row.length);
      const tallest = Math.max(...shown.map((row) => row.some((l) => l.slots) ? FIT.laneBlock + fit.card * RATIO
        + Math.max(...row.map((l) => l.tucked)) * peek(fit.card) : FIT.emptyRow));
      const used = shown.length * tallest + FIT.rowGap * (shown.length - 1);
      const room = box.height - FIT.pad - FIT.seatTop - FIT.inset - FIT.shelf - FIT.rowGap - fit.hand * RATIO - seatBand;
      assert.ok(used <= room, `${seats.length} seats, ${rows.length} rows: ${used} > ${room}`);
    });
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

test("an empty lane beside a full one counts toward the row's width", () => {
  // 1280x800: nine stack entries beside the empty creature lane, as the table renders them.
  const field = at1280.width - FIT.pad * 2 - FIT.rail - FIT.pad;
  const rows = [[lane(0), lane(9)], [lane(0)], [lane(0)]];
  const fit = fitCards({ ...at1280, rows });
  const [emptyGap, stackGap] = fit.gaps[0];
  assert.equal(emptyGap, stackGap);
  const need = FIT.laneInline + FIT.laneGap + FIT.laneInline + 9 * fit.card + 8 * stackGap;
  assert.ok(need <= field, `${need} > ${field} at card ${fit.card}`);
  // Alone, the stack lane fits at the base card; the empty lane beside it takes its room.
  assert.equal(fitCards({ ...at1280, rows: [[lane(9)], [lane(0)], [lane(0)]] }).card, baseCard(1280));
  assert.ok(fit.card < baseCard(1280));
});

test("the viewer's chip alone is the whole band, and the board shown moves no chip", () => {
  for (const box of [at1280, at1440, at1920]) {
    const solo = fitCards({ ...box, rows: crowded, seats: [live] });
    const bare = fitCards({ ...box, rows: crowded, seats: [] });
    assert.ok(solo.card >= FIT.min && solo.card <= bare.card && solo.seatWidths[0] > box.width - 3 * FIT.pad - 2 * FIT.seatGap, `${box.width}: ${solo.card} ${solo.seatWidths}`);
  }
  // Six chips at 1100x650, from a crowded board of your own to a seat whose
  // board is nearly bare: the band's widths and rows hold.
  const bare = [[lane(0)], [lane(0)], [lane(1)]];
  const six = [live, live, live, out, live, live];
  for (const box of [{ ...at1280, width: 1100, height: 650 }, at1280, at1440]) {
    const own = fitCards({ ...box, rows: crowded, seats: six });
    for (const rows of [bare, small]) {
      const other = fitCards({ ...box, rows, seats: six });
      assert.deepEqual(other.seatWidths, own.seatWidths, `${box.width}x${box.height}`);
      assert.equal(other.seatScroll, own.seatScroll, `${box.width}x${box.height}`);
    }
  }
});

test("the opening hand keeps the viewer's chip above it and still fits with its choice", () => {
  for (const box of [at1280, at1440, at1920, { ...at1280, width: 1100, height: 650 }]) {
    const bare = fitCards({ ...box, rows: [], opening: true });
    const opening = fitCards({ ...box, rows: [], opening: true, seats: [live] });
    assert.equal(opening.seatWidths.length, 1);
    assert.ok(opening.hand <= bare.hand, `${box.width}: ${opening.hand} ${bare.hand}`);
    assert.ok(FIT.seatStrip + 2 * FIT.seatGap + FIT.rowGap + opening.hand * RATIO + FIT.promptRoom + FIT.pad * 2 <= box.height, `${box.width}: ${opening.hand}`);
  }
});

test("the shelf under the rim comes out of the felt, never the hand, and fits at the smallest table", () => {
  // The hand keeps its size; the board gives up the shelf.
  assert.equal(fitCards({ ...at1440, rows: [] }).hand, handCard(1440, 846));
  const self = { lane: lane(0), open: false, self: true };
  // 28rem, the table's minimum: an empty board's rows, the band, the shelf and the hand all fit.
  for (const width of [1024, 1280, 1440]) {
    const box = { width, height: 448, hand: 7, opening: false };
    const fit = fitCards({ ...box, rows: [[lane(0)], [lane(0)], [lane(0)]], seats: [self] });
    const used = FIT.pad + FIT.seatStrip + FIT.rowGap + FIT.seatTop + 3 * FIT.emptyRow + 2 * FIT.rowGap
      + FIT.rowGap + FIT.shelf + fit.hand * RATIO + FIT.inset;
    assert.ok(used <= box.height, `${width}: ${used}`);
  }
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

test("a prompt over a board that already overflows takes no more hand than its own height", () => {
  const seats = [live, live, live, live];
  const over = [[lane(10, 2, 3)], [lane(8, 0, 3, 4)], [lane(12, 3, 2)], [lane(6, 0, 2)]];
  for (const box of [at1440, { ...at1920, height: 1000 }]) {
    const without = fitCards({ ...box, rows: over, seats, rowSetting: 3 });
    assert.equal(without.card, FIT.min);
    for (const prompt of [8, 60]) {
      const fit = fitCards({ ...box, rows: over, seats, prompt, rowSetting: 3 });
      assert.equal(fit.hand, Math.max(FIT.handMin, without.hand - Math.ceil((prompt + FIT.rowGap) / RATIO)), `${box.width}x${box.height} ${prompt}: ${fit.hand}`);
    }
  }
  assert.equal(fitCards({ ...at1440, rows: over, seats, prompt: 400, rowSetting: 3 }).hand, FIT.handMin);
});
