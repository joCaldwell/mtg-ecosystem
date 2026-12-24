/** Routes of the lines over the table, in table pixels: the stack's target
 * arrows (PlayStackArrows), who blocks whom and what pays for what
 * (PlayBlockLines, `toBlocked`).
 * A stack route leaves the stack object's left edge and ends in an arrowhead
 * whose tip meets the centre of the target's edge facing the stack. */

export interface Point { readonly x: number; readonly y: number }
export interface Box { readonly x: number; readonly y: number; readonly width: number; readonly height: number }
export interface Route { readonly path: string; readonly head: string }

/** Arrowhead length; its base is 0.6 of that each side of the line. */
export const HEAD = 7;
/** The gap route runs this far below the chip band's lowest chip, over the
 * pile rail's top padding (PlayTable.module.css .rail), and this far left of the rail. */
export const LANE = 14;
/** A target's ring stands this far out from its box. */
export const RING = 3;

/** A box grown by `by` on every side, such as its ring. */
export const grow = (box: Box, by: number): Box => ({ x: box.x - by, y: box.y - by, width: box.width + 2 * by, height: box.height + 2 * by });
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

function head(tip: Point, dir: Point, long = HEAD): { base: Point; head: string } {
  const base = { x: tip.x - dir.x * long, y: tip.y - dir.y * long }, w = long * .6;
  return { base, head: `M${tip.x},${tip.y} L${base.x - dir.y * w},${base.y + dir.x * w} L${base.x + dir.y * w},${base.y - dir.x * w}Z` };
}

/** A card on the shown board: a curve that leaves the stack heading left and
 * arrives square to the facing edge. `past` first runs it along the lane
 * under the chip band to `past.x`, clear of the pile rail between, and the
 * curve starts there; the bend onto the lane stays right of `floor` (the
 * rail's right edge). `beside`, for a rail pile, keeps it between the stack
 * and the pile's facing side, off the rail's other piles and labels. */
export function toBox(start: Point, box: Box, { past, floor, beside }: { past?: Point | undefined; floor?: number | undefined; beside?: boolean } = {}): Route {
  const from = past ?? start;
  const cx = box.x + box.width / 2, cy = box.y + box.height / 2;
  const dx = (from.x - cx) / Math.max(1, box.width / 2), dy = (from.y - cy) / Math.max(1, box.height / 2);
  const side = beside || Math.abs(dx) >= Math.abs(dy);
  const tip = side ? { x: dx > 0 ? box.x + box.width + 1 : box.x - 1, y: cy } : { x: cx, y: dy > 0 ? box.y + box.height + 1 : box.y - 1 };
  const dir = side ? { x: dx > 0 ? -1 : 1, y: 0 } : { x: 0, y: dy > 0 ? -1 : 1 };
  const { base, head: mark } = head(tip, dir);
  // Off the lane onto a card's top edge: straight down, never back up past the lane.
  const drop = !!past && !side;
  const k = drop ? Math.max(0, (base.y - from.y) / 2)
    : Math.min(clamp(Math.hypot(base.x - from.x, base.y - from.y) * .4, 24, 160), beside ? Math.max(0, from.x - base.x) : Infinity);
  const lead = past ? along(start, past.y, past.x, floor) : `M${start.x},${start.y}`;
  const out = drop ? { x: from.x, y: from.y + k } : { x: from.x - k, y: from.y };
  return { head: mark, path: `${lead} C${out.x},${out.y} ${base.x - dir.x * k},${base.y - dir.y * k} ${base.x},${base.y}` };
}

/** From `start` onto the lane at `lane` by a short bend, kept right of
 * `floor`, then along it to `x`. */
function along(start: Point, lane: number, x: number, floor = -Infinity): string {
  const rise = Math.abs(start.y - lane), run = clamp(rise * 1.5, 20, Math.min(60, start.x - x, start.x - floor));
  const bend = rise < 2 ? '' : `C${start.x - run / 2},${start.y} ${start.x - run / 2},${lane} ${start.x - run},${lane} `;
  return `M${start.x},${start.y} ${bend}H${x}`;
}

/** A seat chip above the stack, by the gap under the whole chip band
 * (`lane`): along it, then up at `x` to a ring's width under the chip.
 * Null when
 * the chip lies below the start or not left of it. */
export function toSeat(start: Point, chip: Box, lane: number, x: number, floor?: number | undefined): Route | null {
  const bottom = chip.y + chip.height + RING + 1;
  if (start.y < chip.y || x > start.x - 28) return null;
  const dir = { x: 0, y: -1 };
  const { base, head: mark } = head({ x, y: bottom }, dir);
  const r = clamp(Math.abs(lane - base.y), 0, 6);
  return { head: mark, path: `${along(start, lane, x + r, floor)} Q${x},${lane} ${x},${lane + dir.y * r} V${base.y}` };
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

/** A route whose `start` lies under the hanging list it leaves: a short bend
 * joins it to the list's bottom edge at `foot`. */
export function fromUnder(route: Route, start: Point, foot: number): Route {
  const x = start.x + 20;
  return { ...route, path: route.path.replace(/^M\S+/, `M${x},${Math.min(foot, start.y - 2)} Q${x},${start.y} ${start.x},${start.y}`) };
}

/** Another stack object: a bracket standing `out` past the list's left edge. */
export function toStackObject(start: Point, target: Box, out = 18): Route {
  const y = target.y + target.height / 2, x = Math.min(start.x, target.x) - out;
  const { base, head: mark } = head({ x: target.x - 1, y }, { x: 1, y: 0 });
  return { head: mark, path: `M${start.x},${start.y} H${x} V${y} H${base.x}` };
}

/** From a blocker to an attacker it blocks, by the edges that face each
 * other; where the two lie side by side (two boards next to each other) it
 * hangs under both, clear of the cards between, or runs `over` them, that far
 * up. `at` is how far along its edge each end stands, so lines that share a
 * creature fan out. A `high` one turns down only at its end, above those
 * that run over. */
export function toBlocked(blocker: Box, attacker: Box, at: { readonly from: number; readonly to: number }, { long = 10, over, high }: { long?: number | undefined; over?: number | undefined; high?: boolean | undefined } = {}): Route & { readonly dot: Point } {
  const above = attacker.y + attacker.height / 2 < blocker.y, below = blocker.y + blocker.height < attacker.y + attacker.height / 2;
  const beside = !above && !below, arch = beside && over !== undefined, onTop = below || arch;
  const x = blocker.x + blocker.width * at.from, to = attacker.x + attacker.width * at.to;
  const dot = { x, y: above || arch ? blocker.y + 7 : blocker.y + blocker.height - 7 };
  const { base, head: mark } = head({ x: to, y: onTop ? attacker.y - 1 : attacker.y + attacker.height + 1 }, { x: 0, y: onTop ? 1 : -1 }, long);
  const bend = arch ? Math.min(dot.y, base.y) - over : beside ? Math.max(dot.y, base.y) + clamp(Math.abs(to - x) * .12, 18, 44) : high && below ? dot.y : (dot.y + base.y) / 2;
  return { head: mark, dot, path: `M${x},${dot.y} C${x},${bend} ${to},${bend} ${to},${base.y}` };
}
