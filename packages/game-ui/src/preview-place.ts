import { settledBox } from './bar-flow.ts';
import { FIT, RATIO } from './play-fit.ts';

/** The preview's widest face, in px, in a window up to 2048 px wide (PlayPreview.module.css). */
export const PREVIEW_W = 320;
/** Its widest face in a window this wide: 400 px at 2560, 600 at 3840. */
export const previewMost = (windowWidth: number) => Math.max(PREVIEW_W, Math.round(windowWidth / 6.4));
/** Room under the image for the state strip, other-face hint and one row of
 * attachment chips, reserved for every card so the size never changes. */
export const PREVIEW_STRIPS = 40 + 24 + 40;
/** A preview narrower than this many times its card's shown width only repeats the card. */
export const PREVIEW_GAIN = 1.4;

/** A box in px from the table's top left. */
export interface PreviewBox {
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
}

/** What a preview on an open stage keeps clear of, in order of weight. */
export interface PreviewStage {
  /** The whole veiled table. */
  readonly area: PreviewBox;
  /** The stage's heading, every choice's words and buttons, the decision bar. */
  readonly words: readonly PreviewBox[];
  /** All the choices together, faces and words. */
  readonly group: PreviewBox;
}

export const meets = (a: PreviewBox, b: PreviewBox) => a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
/** A preview's box at a spot. */
export const boxAt = (spot: { readonly left: number; readonly top: number }, width: number, height: number): PreviewBox =>
  ({ left: spot.left, top: spot.top, right: spot.left + width, bottom: spot.top + height });

/** Where a `width` by `height` box fits inside `area`, `gap` clear of every
 * box of `avoid`: as near `near` as it can, the rightmost of equals. */
export function freeSpot(area: PreviewBox, avoid: readonly PreviewBox[], width: number, height: number, near: { readonly left: number; readonly top: number }, gap: number = FIT.pad) {
  const round = avoid.map((box) => ({ left: box.left - gap, right: box.right + gap, top: box.top - gap, bottom: box.bottom + gap }));
  const inside = (at: number, low: number, high: number) => at >= low && at <= high;
  const lefts = [near.left, area.right - width, area.left, ...round.flatMap((box) => [box.right, box.left - width])].filter((x) => inside(x, area.left, area.right - width));
  const tops = [near.top, area.top, area.bottom - height, ...round.flatMap((box) => [box.bottom, box.top - height])].filter((y) => inside(y, area.top, area.bottom - height));
  let best: { left: number; top: number } | null = null, least = Infinity;
  for (const left of lefts) for (const top of tops) {
    const far = Math.abs(left - near.left) + Math.abs(top - near.top);
    if ((far < least || (far === least && left > best!.left)) && !round.some((box) => meets(box, boxAt({ left, top }, width, height)))) { best = { left, top }; least = far; }
  }
  return best;
}

/** Places a stage card's preview: beside the whole group of choices, else over
 * other cards' faces, at last over its own card, never over words. The widest
 * face each allows, from `least` to `most` px, with room under it for its strips,
 * else with its lines beside it; a side too narrow to read gives way to a
 * wider face over the group. `height` is the rendered preview's, once it has
 * one. One group gives one place, whichever card is pointed at, unless that
 * card lies under it. Null where no such face fits. */
export function placeOnStage({ area, words, group }: PreviewStage, card: PreviewBox, least: number, most: number, height?: number): { left: number; top: number; width: number; over: boolean } | null {
  const near = { left: group.right + FIT.pad, top: group.top }, readable = Math.max(least, PREVIEW_W / 2);
  const widest = (avoid: readonly PreviewBox[], strips: number, from: number) => {
    const at = (width: number) => freeSpot(area, avoid, width, width * RATIO + strips, near);
    let width = Math.ceil(from), spot = at(width);
    if (!spot) return null;
    for (let high = most + 1; high - width > 1;) {
      const middle = (width + high) >> 1, found = at(middle);
      if (found) { width = middle; spot = found; } else high = middle;
    }
    return { ...spot, width };
  };
  for (const [from, over] of [[readable, 'none'], [readable, 'others'], [least, 'none'], [least, 'others'], [least, 'all']] as const) for (const strips of [PREVIEW_STRIPS, 0]) {
    let avoid = over === 'none' ? [...words, group] : words, found = widest(avoid, strips, from);
    if (found && over === 'others' && meets(boxAt(found, found.width, found.width * RATIO + strips), card)) found = widest(avoid = [...words, card], strips, from);
    if (!found) continue;
    // Taller than its reserve: it moves up as far as it must, where it can.
    const tall = height !== undefined && height > found.width * RATIO + strips && freeSpot(area, avoid, found.width, height, found);
    return { ...found, ...(tall || {}), over: over !== 'none' };
  }
  return null;
}

/** Where a preview at `box` ends by: the next words under it, or the table's end. */
export const roomUnder = ({ area, words }: PreviewStage, box: PreviewBox) =>
  Math.min(area.bottom, ...words.filter((w) => w.top >= box.top && w.left < box.right && w.right > box.left).map((w) => w.top - FIT.pad));

/** An element's box in px from `table` as it rests: unlike a client rect, it
 * leaves out a hover's lift, a slide and the stage's opening. */
function restingBox(element: HTMLElement, table: HTMLElement): PreviewBox {
  let left = 0, top = 0;
  for (let at: HTMLElement | null = element; at && at !== table; at = at.offsetParent as HTMLElement | null) {
    left += at.offsetLeft + (at === element ? 0 : at.clientLeft);
    top += at.offsetTop + (at === element ? 0 : at.clientTop);
  }
  for (let up = element.parentElement; up && up !== table; up = up.parentElement) { left -= up.scrollLeft; top -= up.scrollTop; }
  return boxAt({ left, top }, element.offsetWidth, element.offsetHeight);
}

/** Reads an open stage: its choices and words as they rest (those scrolled
 * away left out), the pointed card's own box and the decision bar's top. */
export function readStage(table: HTMLElement, stage: HTMLElement, pointed: HTMLElement, area: PreviewBox): { stage: PreviewStage; card: PreviewBox; floor: number } {
  const boxes = (selector: string) => [...stage.querySelectorAll<HTMLElement>(selector)].flatMap((element) => {
    if (!element.offsetWidth || element.closest('[inert]')) return [];
    let box = restingBox(element, table);
    for (let up = element.parentElement; up && up !== stage; up = up.parentElement) if (/auto|scroll/.test(getComputedStyle(up).overflowY)) {
      const view = restingBox(up, table);
      box = { left: Math.max(box.left, view.left), right: Math.min(box.right, view.right), top: Math.max(box.top, view.top), bottom: Math.min(box.bottom, view.bottom) };
    }
    return box.right > box.left && box.bottom > box.top ? [box] : [];
  });
  const origin = table.getBoundingClientRect();
  const bars = [...table.querySelectorAll<HTMLElement>('[data-play-prompt] [data-play-keep]')].map((bar) => {
    const box = settledBox(bar);
    return boxAt({ left: box.left - origin.left, top: box.top - origin.top }, box.right - box.left, box.bottom - box.top);
  });
  // A card of no group, such as a Gallery list's own large one, stands where it is drawn.
  const rect = pointed.getBoundingClientRect();
  const grouped = pointed.closest('[data-stage-card], [data-play-slot]') !== null;
  const card = grouped ? restingBox(pointed, table)
    : boxAt({ left: rect.left - origin.left, top: rect.top - origin.top }, rect.width, rect.height);
  // One of a group counts there already, without its part scrolled out of sight.
  const choices = [...grouped ? [] : [card], ...boxes('[data-stage-card], [data-stage-group], [data-play-slot]')];
  return { card, floor: Math.min(area.bottom, ...bars.map((bar) => bar.top)), stage: { area, words: [...boxes('[data-stage-words]'), ...bars],
    group: { left: Math.min(...choices.map((b) => b.left)), right: Math.max(...choices.map((b) => b.right)), top: Math.min(...choices.map((b) => b.top)), bottom: Math.max(...choices.map((b) => b.bottom)) } } };
}
