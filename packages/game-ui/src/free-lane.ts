/** A rectangle in pixels. */
export interface Lane { x: number; y: number; w: number; h: number }

/** What dice land clear of: field cards, drawers and the rail, the prompt,
 * mana pools, open overlays and roll panels, plus an open roll tray
 * (`data-roll-tray`) anywhere on the page. */
const BLOCKS = '[data-play-field] [data-play-card], [data-play-hand] [data-play-card], aside, [data-play-prompt], [data-play-pool], [data-play-overlay], [data-roll-placement]';
/** Room kept between dice and what they avoid. */
const MARGIN = 6;

/** The largest rectangle of `area` clear of `blocks`, at least `min`, else
 * null; `score` can say what is best in place of its size. Ties keep the first found (left to right, then top to bottom), so
 * one layout always gives one lane. */
export function freeLane(area: Lane, blocks: readonly Lane[], min: { w: number; h: number }, score = (lane: Lane) => lane.w * lane.h): Lane | null {
  const inside = blocks.flatMap((b) => {
    const x = Math.max(area.x, b.x), y = Math.max(area.y, b.y);
    const w = Math.min(area.x + area.w, b.x + b.w) - x, h = Math.min(area.y + area.h, b.y + b.h) - y;
    return w > 0 && h > 0 ? [{ x, y, w, h }] : [];
  });
  const edges = (start: number, size: number, of: (b: Lane) => [number, number]) =>
    [...new Set([start, start + size, ...inside.flatMap(of)])].sort((a, b) => a - b);
  const xs = edges(area.x, area.w, (b) => [b.x, b.x + b.w]), ys = edges(area.y, area.h, (b) => [b.y, b.y + b.h]);
  // free[r][c]: the cell between ys[r]..ys[r+1] and xs[c]..xs[c+1] is clear.
  const free = ys.slice(1).map((bottom, r) => xs.slice(1).map((right, c) =>
    !inside.some((b) => b.x < right && b.x + b.w > xs[c]! && b.y < bottom && b.y + b.h > ys[r]!)));
  let best: Lane | null = null, most = 0;
  for (let c0 = 0; c0 < xs.length - 1; c0++) {
    const open = free.map(() => true);
    for (let c1 = c0; c1 < xs.length - 1; c1++) {
      const w = xs[c1 + 1]! - xs[c0]!;
      let r0 = 0;
      for (let r = 0; r < free.length; r++) {
        open[r] = open[r]! && free[r]![c1]!;
        if (!open[r]) { r0 = r + 1; continue; }
        const h = ys[r + 1]! - ys[r0]!;
        if (w < min.w || h < min.h) continue;
        const lane = { x: xs[c0]!, y: ys[r0]!, w, h }, worth = score(lane);
        if (worth > most) { best = lane; most = worth; }
      }
    }
  }
  return best;
}

/** Where dice thrown on `canvas` land, relative to it: the table's largest
 * free lane of at least about 9×7rem, else the band above the hand clear of
 * the drawers. Measured once per throw. */
export function diceLane(canvas: HTMLElement): Lane {
  const table = canvas.closest('[data-play-table]') ?? canvas.ownerDocument.body;
  const box = canvas.getBoundingClientRect(), area = { x: 0, y: 0, w: box.width, h: box.height };
  const rem = parseFloat(getComputedStyle(canvas.ownerDocument.documentElement).fontSize) || 16;
  const min = { w: 9 * rem, h: 7 * rem };
  const rects = Array.from([...table.querySelectorAll(BLOCKS), ...canvas.ownerDocument.querySelectorAll('[data-roll-tray]')], (el) => {
    const r = el.getBoundingClientRect();
    return { el, lane: { x: r.left - box.left - MARGIN, y: r.top - box.top - MARGIN, w: r.width + 2 * MARGIN, h: r.height + 2 * MARGIN } };
  }).filter(({ lane }) => lane.w > 2 * MARGIN && lane.h > 2 * MARGIN);
  const band = { x: 0, y: Math.max(0, area.h - min.h), w: area.w, h: Math.min(area.h, min.h) };
  return freeLane(area, rects.map((r) => r.lane), min)
    ?? freeLane(band, rects.filter(({ el }) => el.tagName === 'ASIDE').map((r) => r.lane), { w: Math.min(min.w, area.w), h: band.h })
    ?? band;
}
