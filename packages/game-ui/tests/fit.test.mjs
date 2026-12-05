import assert from "node:assert/strict";
import test from "node:test";
import { baseCard, FIT, fitCards, handCard, peek, RATIO, seatTarget } from "../src/play-fit.ts";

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
    const band = box.width - FIT.pad * 2;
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
  const open = (slots) => ({ lane: lane(slots), open: true });
  const out = { lane: lane(0), open: false, out: true };
  // Four defeated pills and one live seat on narrowing bands (a drawer open at 1280).
  for (const width of [1280, 1040, 890, 800, 640, 320]) {
    const fit = fitCards({ ...at1280, width, rows: small, seats: [out, out, out, out, open(6)] });
    const band = width - FIT.pad * 2;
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
  const out = { lane: lane(0), open: false, out: true };
  const live = { lane: lane(3), open: true };
  const short = { ...at1280, width: 890 }, tall = { ...short, height: 900 }; // the log drawer takes the rest
  const band = short.width - FIT.pad * 2;
  const early = [[lane(1)], [], [lane(3)]];
  const cases = [
    // Four pills narrow so the live seat keeps their row: no pill-only row.
    { box: short, seats: [out, out, out, out, live], wraps: false },
    // Five live seats and a pill keep one row that scrolls inside itself on
    // a short table, and wrap on a taller one...
    { box: short, seats: [out, live, live, live, live, live], wraps: false },
    { box: tall, seats: [out, live, live, live, live, live], wraps: true },
    { box: short, seats: [live, live, live, live, live, live], wraps: false },
  ];
  for (const { box, seats, wraps } of cases) {
    // ...whichever board the field shows: the band never rewraps on a switch.
    const fits = [early, small, crowded].map((board) => fitCards({ ...box, rows: board, seats }));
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
      if (wraps && board === crowded) return; // a crowded board under a wrapped band falls to FIT.min
      const height = (i) => seats[i].out ? FIT.seatPillHeight + FIT.seatPillDrop
        : FIT.seatStrip + FIT.laneBlock + fit.seatCards[i] * RATIO + FIT.seatCaption + FIT.seatFoot;
      const seatBand = rows.reduce((sum, row) => sum + Math.max(...row.map(height)), 0) + FIT.seatGap * (rows.length - 1) + FIT.rowGap;
      const used = board.reduce((sum, row, i) => sum + (i ? FIT.rowGap : 0) + (row.length ? FIT.laneBlock + fit.card * RATIO
        + Math.max(...row.map((l) => l.tucked)) * peek(fit.card) : FIT.emptyRow), 0);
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

test("the viewer's chip always heads the band; showing a seat's board moves no chip", () => {
  const self = { lane: lane(0), open: false, self: true };
  const empty = { lane: lane(0), open: false };
  const open = (slots) => ({ lane: lane(slots), open: true });
  // Alone, the chip is the band: one strip over a board that still fits.
  for (const box of [at1280, at1440, at1920]) {
    const solo = fitCards({ ...box, rows: crowded, seats: [self] });
    const bare = fitCards({ ...box, rows: crowded, seats: [] });
    assert.ok(solo.card >= FIT.min && solo.card <= bare.card && solo.seatWidths[0] > box.width - FIT.rail - 4 * FIT.pad, `${box.width}: ${solo.card} ${solo.seatWidths}`);
  }
  // The viewer's chip is no seat for the lone seat's larger cards.
  const lone = fitCards({ ...at1920, rows: small, seats: [self, open(3)] });
  assert.ok(lone.seatCards[1] > seatTarget(1920, 3), `${lone.seatCards}`);
  // A shown seat folds to its strip but keeps its width, so no chip moves;
  // the band is no taller for it.
  const seats = [self, open(6), open(2), empty];
  const mine = fitCards({ ...at1440, rows: small, seats });
  const theirs = fitCards({ ...at1440, rows: small, seats: seats.map((seat, i) => i === 1 ? { ...seat, shown: true } : seat) });
  assert.deepEqual(theirs.seatWidths, mine.seatWidths);
  assert.ok(theirs.card >= mine.card, `${theirs.card} ${mine.card}`);
  // Nor does the board shown change the band's rows: six seats at 1100x650,
  // from a crowded board of your own to a seat whose board is nearly bare
  // (which once wrapped five 176px chips over a 914px one).
  const bare = [[lane(0)], [lane(0)], [lane(1)]];
  for (const six of [[self, empty, open(3), empty, empty, empty], [self, open(7), open(2), empty, open(4), open(1)]]) {
    for (const box of [{ ...at1280, width: 1100, height: 650 }, at1280, at1440]) {
      const own = fitCards({ ...box, rows: crowded, seats: six });
      for (const [shown, rows] of [[2, bare], [3, small], [4, crowded]]) {
        const other = fitCards({ ...box, rows, seats: six.map((seat, i) => ({ ...seat, shown: i === shown })) });
        assert.deepEqual(other.seatWidths, own.seatWidths, `${box.width}x${box.height}, seat ${shown}`);
        assert.equal(other.seatScroll, own.seatScroll, `${box.width}x${box.height}, seat ${shown}`);
      }
    }
  }
});

test("the opening hand keeps the viewer's chip above it and still fits with its choice", () => {
  const self = { lane: lane(0), open: false, self: true };
  for (const box of [at1280, at1440, at1920, { ...at1280, width: 1100, height: 650 }]) {
    const bare = fitCards({ ...box, rows: [], opening: true });
    const opening = fitCards({ ...box, rows: [], opening: true, seats: [self] });
    assert.equal(opening.seatWidths.length, 1);
    assert.ok(opening.hand <= bare.hand, `${box.width}: ${opening.hand} ${bare.hand}`);
    assert.ok(FIT.seatStrip + FIT.rowGap + opening.hand * RATIO + FIT.promptRoom + FIT.pad * 2 <= box.height, `${box.width}: ${opening.hand}`);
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
