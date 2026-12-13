/** Target-arrow routes for the stack (PlayStackArrows), in table pixels.
 * Each route leaves the stack object's left edge and ends in an arrowhead
 * whose tip meets the centre of the target's edge facing the stack. */

export interface Point { readonly x: number; readonly y: number }
export interface Box { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
export interface Route { readonly path: string; readonly head: string }

/** Arrowhead length; its base is 0.6 of that each side of the line. */
export const HEAD = 7;
/** The gap route runs this far below the chip band's lowest chip. */
export const LANE = 14;
/** A card tag's top hangs this far under the lane. */
export const TAG_DROP = 11;
/** A target's ring stands this far out from its box. */
export const RING = 3;

/** A box grown by `by` on every side, such as its ring. */
export const grow = (box: Box, by: number): Box => ({ x: box.x - by, y: box.y - by, width: box.width + 2 * by, height: box.height + 2 * by });
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

function head(tip: Point, dir: Point): { base: Point; head: string } {
  const base = { x: tip.x - dir.x * HEAD, y: tip.y - dir.y * HEAD }, w = HEAD * .6;
  return { base, head: `M${tip.x},${tip.y} L${base.x - dir.y * w},${base.y + dir.x * w} L${base.x + dir.y * w},${base.y - dir.x * w}Z` };
}

/** A card on the shown board: a curve that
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

/** A seat chip above the stack, by the gap under the whole chip band
 * (`lane`): along it, then up at `x` into the bottom edge of the chip's ring;
 * with `tag`, down at `x` into the top of a tag hung TAG_DROP under the lane
 * (a card on a board not shown), so the lane stays clear of tags. Null when
 * the chip lies below the start or not left of it. */
export function toSeat(start: Point, chip: Box, lane: number, x: number, tag = false): Route | null {
  const bottom = chip.y + chip.height + RING + 1;
  if (start.y < chip.y || x > start.x - 28) return null;
  const dir = { x: 0, y: tag ? 1 : -1 };
  const { base, head: mark } = head({ x, y: tag ? lane + TAG_DROP - 1 : bottom }, dir);
  const r = clamp(Math.abs(lane - base.y), 0, 6);
  const rise = Math.abs(start.y - lane), run = clamp(rise * 1.5, 20, Math.min(60, start.x - x - r));
  const bend = rise < 2 ? '' : `C${start.x - run / 2},${start.y} ${start.x - run / 2},${lane} ${start.x - run},${lane} `;
  return { head: mark, path: `M${start.x},${start.y} ${bend}H${x + r} Q${x},${lane} ${x},${lane + dir.y * r} V${base.y}` };
}

/** Where a route rises into `chip`: the middle of its bottom edge or, when
 * chips of a lower row (a wrapped band) lie under that, the nearest gap
 * between them. */
export function riseAt(chip: Box, below: readonly Box[]): number {
  const centre = chip.x + chip.width / 2;
  const open = (x: number) => x >= chip.x + 12 && x <= chip.x + chip.width - 12 && !below.some((b) => x >= b.x - 1 && x <= b.x + b.width + 1);
  const gaps = [centre, ...below.flatMap((b) => [b.x - 3, b.x + b.width + 3])].filter(open);
  return gaps.sort((p, q) => Math.abs(p - centre) - Math.abs(q - centre))[0] ?? centre;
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
