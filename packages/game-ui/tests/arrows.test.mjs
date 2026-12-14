import assert from "node:assert/strict";
import test from "node:test";
import { chipSpan, LANE, riseAt, toBox, toSeat } from "../src/play-arrows.ts";

const tip = (route) => route.head.match(/^M([-\d.]+),([-\d.]+)/).slice(1).map(Number);
const ys = (route) => [...route.path.matchAll(/[ ,]([-\d.]+)(?= |$|[A-Z])|V([-\d.]+)/g)].map((m) => Number(m[1] ?? m[2]));

test("stack arrows meet the centre of the target's facing edge and pass under the seat chips", () => {
  const start = { x: 1157, y: 101 }, chip = { x: 840, y: 17, width: 275, height: 60 };
  // A player: up to the middle of the chip's bottom edge, never above the gap under the band.
  const seat = toSeat(start, chip, 77 + LANE, riseAt(chip, []));
  assert.deepEqual(tip(seat), [977.5, 81]);
  assert.ok(Math.min(...ys(seat)) >= 81 && ys(seat).includes(77 + LANE));
  // A wrapped band: it rises through the gap between the chips of the row below.
  assert.equal(riseAt(chip, [{ x: 700, y: 83, width: 300, height: 60 }, { x: 1006, y: 83, width: 300, height: 60 }]), 1003);
  // A card on the shown board, left of the stack: its right edge's middle.
  assert.deepEqual(tip(toBox(start, { x: 425, y: 115, width: 120, height: 160 })), [546, 195]);
  // Past the pile rail: along the lane to its left edge first, never across it.
  assert.match(toBox(start, { x: 425, y: 115, width: 120, height: 160 }, { past: { x: 940, y: 91 } }).path, /,91 H940 C[\d.]+,91 /);
  // A rail pile far below: met from the stack's side, the curve kept between them.
  const pile = toBox(start, { x: 1000, y: 500, width: 80, height: 110 }, { beside: true });
  assert.deepEqual(tip(pile), [1081, 555]);
  assert.ok([...pile.path.matchAll(/(?:^M| |C)([-\d.]+),/g)].every((m) => Number(m[1]) >= 1088));
  // A chip under a narrow window's drawer gets no arrow.
  assert.equal(chipSpan({ x: 740, y: 101 }, { x: 700, y: 17, width: 275, height: 60 }), null);
});
