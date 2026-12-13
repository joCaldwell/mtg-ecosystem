/** Target-arrow routes for the stack (PlayStackArrows), in table pixels.
 * Each route leaves the stack object's left edge and ends in an arrowhead
 * whose tip meets the centre of the target's edge facing the stack. */

export interface Point { readonly x: number; readonly y: number }
export interface Box { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
export interface Route { readonly path: string; readonly head: string }

/** Arrowhead length; its base is 0.6 of that each side of the line. */
export const HEAD = 7;
/** The gap route runs this far below a seat chip, under the chip row. */
export const LANE = 14;
/** A target's ring stands this far out from its box. */
export const RING = 3;

/** A box grown by `by` on every side, such as its ring. */
export const grow = (box: Box, by: number): Box => ({ x: box.x - by, y: box.y - by, width: box.width + 2 * by, height: box.height + 2 * by });
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

function head(tip: Point, dir: Point): { base: Point; head: string } {
  const base = { x: tip.x - dir.x * HEAD, y: tip.y - dir.y * HEAD }, w = HEAD * .6;
  return { base, head: `M${tip.x},${tip.y} L${base.x - dir.y * w},${base.y + dir.x * w} L${base.x + dir.y * w},${base.y - dir.x * w}Z` };
}

/** A card on the shown board, or any box with no gap route: a curve that
 * leaves the stack heading left and arrives square to the facing edge. */
export function toBox(start: Point, box: Box): Route {
  const cx = box.x + box.width / 2, cy = box.y + box.height / 2;
  const dx = (start.x - cx) / Math.max(1, box.width / 2), dy = (start.y - cy) / Math.max(1, box.height / 2);
  const side = Math.abs(dx) >= Math.abs(dy);
  const tip = side ? { x: dx > 0 ? box.x + box.width + 1 : box.x - 1, y: cy } : { x: cx, y: dy > 0 ? box.y + box.height + 1 : box.y - 1 };
  const dir = side ? { x: dx > 0 ? -1 : 1, y: 0 } : { x: 0, y: dy > 0 ? -1 : 1 };
  const { base, head: mark } = head(tip, dir);
  const k = clamp(Math.hypot(base.x - start.x, base.y - start.y) * .4, 24, 160);
  return { head: mark, path: `M${start.x},${start.y} C${start.x - k},${start.y} ${base.x - dir.x * k},${base.y - dir.y * k} ${base.x},${base.y}` };
}

/** A seat chip above and left of the stack: up into the gap under the chip
 * row, along it, then into the chip. `tag` ends it at the right edge of a
 * tag hung under the chip (a card on a board not shown); otherwise it rises
 * into the centre of the bottom edge of the chip's ring. */
export function toSeat(start: Point, chip: Box, tag?: Point): Route {
  const lane = chip.y + chip.height + LANE, bottom = chip.y + chip.height + RING + 1;
  const tip = tag ? { x: tag.x + 1, y: lane } : { x: chip.x + chip.width / 2, y: bottom };
  const { base, head: mark } = head(tip, tag ? { x: -1, y: 0 } : { x: 0, y: -1 });
  const r = tag ? 0 : clamp(lane - base.y, 0, 6), end = tag ? base.x : tip.x + r;
  // No room for the gap route (the chip is not up and to the left): a curve.
  if (start.y < bottom || end > start.x - 20) return toBox(start, grow(chip, RING));
  const rise = Math.abs(start.y - lane), run = clamp(rise * 1.5, 20, Math.min(60, start.x - end));
  const path = `M${start.x},${start.y} ` + (rise < 2 ? '' : `C${start.x - run / 2},${start.y} ${start.x - run / 2},${lane} ${start.x - run},${lane} `) + `H${end}`;
  return { head: mark, path: tag ? path : `${path} Q${tip.x},${lane} ${tip.x},${lane - r} V${base.y}` };
}

/** The part of a seat chip left of the stack: a narrow window's drawer lies
 * over the end of the chip row. Null when too little of it shows to point at. */
export function chipSpan(start: Point, chip: Box): Box | null {
  const right = Math.min(chip.x + chip.width, start.x - 20);
  return right - chip.x < 48 ? null : { ...chip, width: right - chip.x };
}

/** Another stack object: a bracket out past the drawer's left edge. */
export function toStackObject(start: Point, target: Box): Route {
  const y = target.y + target.height / 2, x = Math.min(start.x, target.x) - 18;
  const { base, head: mark } = head({ x: target.x - 1, y }, { x: 1, y: 0 });
  return { head: mark, path: `M${start.x},${start.y} H${x} V${y} H${base.x}` };
}
