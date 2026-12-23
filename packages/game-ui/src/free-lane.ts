/** A rectangle in pixels. */
export interface Lane { x: number; y: number; w: number; h: number }

/** What dice land clear of: field cards, drawers and the rail, the prompt,
 * mana pools, open overlays and roll panels, plus an open roll tray
 * (`data-roll-tray`) anywhere on the page. */
const BLOCKS = '[data-play-field] [data-play-card], [data-play-hand] [data-play-card], aside, [data-play-prompt], [data-play-pool], [data-play-overlay], [data-roll-placement], [data-cast-row]:not([data-leaving]) [data-cast]';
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

/** What a row of cards lands clear of, relative to `frame`: all that dice do, but the row itself. */
export function laneBlocks(frame: HTMLElement, row: HTMLElement | null): Lane[] {
  const box = frame.getBoundingClientRect(), table = frame.closest('[data-play-table]') ?? frame;
  return [...table.querySelectorAll(BLOCKS)].flatMap((el) => {
    const r = el.getBoundingClientRect();
    return r.width && r.height && !row?.contains(el) ? [{ x: r.left - box.left - 2 * MARGIN, y: r.top - box.top - 2 * MARGIN, w: r.width + 4 * MARGIN, h: r.height + 4 * MARGIN }] : [];
  });
}

/** Where a row's cards stand: `box` holds the heading and the cards, `foot`
 * starts the line under them, `room` its widest, `dim` what lies dimmed below. */
export interface CastSpots { readonly box: Lane; readonly cards: readonly Lane[]; readonly foot: number; readonly room: number; readonly dim?: Lane | undefined }
const HEAD = 26, GAP = 10, RATIO = 1.396;
const foot = (w: number) => w < 580 ? 56 : 30;

/** Places a row of `n` cards, as large as the free felt allows up to a hand
 * card: in the normal view clear of every card, in Panorama over the other
 * players' mats unless attackers stand there, and over the hand when the
 * felt has no readable room. */
export function castSpots(frame: HTMLElement, blocks: readonly Lane[], n: number): CastSpots {
  const outer = frame.getBoundingClientRect();
  const within = (r: DOMRect): Lane => ({ x: r.left - outer.left, y: r.top - outer.top, w: r.width, h: r.height });
  const lane = (selector: string) => { const el = frame.querySelector(selector); return el ? within(el.getBoundingClientRect()) : null; };
  const hand = lane('[data-play-hand]') ?? { x: 0, y: outer.height * .75, w: outer.width, h: outer.height * .25 };
  const widest = lane('[data-play-hand] [data-play-slot]')?.w || 150;
  const sized = ({ w, h }: Lane) => {
    let best: { w: number; cols: number; lines: number } | null = null;
    for (let cols = n; cols > 0; cols--) {
      const lines = Math.ceil(n / cols), card = Math.min(widest, (w - GAP * (cols - 1)) / cols, (h - HEAD - foot(w) - GAP * (lines - 1)) / lines / RATIO);
      if (card > 0 && (!best || card > best.w + 1)) best = { w: card, cols, lines };
    }
    return best;
  };
  const place = (area: Lane, dim?: Lane): CastSpots => {
    const { w, cols, lines } = sized(area) ?? { w: 40, cols: n, lines: 1 }, h = w * RATIO, tall = HEAD + lines * h + (lines - 1) * GAP;
    const top = area.y + Math.max(0, area.h - tall - foot(area.w)) / 2, wide = cols * w + (cols - 1) * GAP, middle = area.x + area.w / 2;
    const cards = Array.from({ length: n }, (_, i) => {
      const line = Math.floor(i / cols), here = line < lines - 1 ? cols : n - cols * (lines - 1);
      return { x: middle - (here * w + (here - 1) * GAP) / 2 + (i % cols) * (w + GAP), y: top + HEAD + line * (h + GAP), w, h };
    });
    return { box: { x: middle - wide / 2, y: top, w: wide, h: tall }, cards, foot: top + tall + 6, room: area.w, dim };
  };
  const mats = [...frame.querySelectorAll<HTMLElement>('[data-opponent-mat]')].map((el) => within((el.parentElement ?? el).getBoundingClientRect()));
  if (mats.length && !frame.querySelector('[data-opponent-mat] [data-attacking]')) {
    const x = Math.min(...mats.map((m) => m.x)), y = Math.min(...mats.map((m) => m.y));
    const area = { x, y, w: Math.max(...mats.map((m) => m.x + m.w)) - x, h: Math.max(...mats.map((m) => m.y + m.h)) - y };
    // The mats' names stand half over their top edge.
    return place(area, { ...area, y: y - 14, h: area.h + 14 });
  }
  const field = lane('[data-play-field]') ?? { x: 0, y: 0, w: outer.width, h: hand.y }, middle = field.x + field.w / 2;
  const most = { w: 0 };
  const best = freeLane(field, blocks, { w: 80, h: HEAD + 80 * RATIO + 30 }, (at) => {
    // Too small for as large a card as another place has.
    if (at.w * at.h < n * most.w * most.w * RATIO) return 0;
    const fit = sized(at);
    if (!fit || fit.w < 80) return 0;
    most.w = Math.max(most.w, fit.w - 12);
    return fit.w - fit.lines * 2 - Math.abs(at.x + at.w / 2 - middle) * .05 - at.h * .002;
  });
  return place(best ?? { ...hand, y: hand.y - HEAD, h: hand.h + HEAD + 30 });
}
