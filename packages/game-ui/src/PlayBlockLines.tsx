import { useEffect, useRef, useState, type RefObject } from 'react';
import { grow, RING, toBlocked, type Box } from './play-arrows.ts';
import { linesCrowded } from './play-badges.ts';
import type { PlayBlock, PlayFunding } from './play-model.ts';
import { boardCard, PlayLines, useLineMarks, type LineMark } from './PlayLines.tsx';

/** One colour for each attacker, told apart on any playmat and from the seats'. */
const COLORS = ['#7fc8ff', '#ffc857', '#ff8fa8', '#8fe08a', '#c8a4ff', '#ff9d5c', '#5fe0d0', '#f2efe6'];

const slotOf = (node: EventTarget | null) => node instanceof Element ? node.closest<HTMLElement>('[data-play-slot][data-play-ids]')?.dataset.playIds ?? null : null;

/** The creature under the pointer, else the focused one, as its stack's handles. */
function usePointed(table: RefObject<HTMLElement | null>, on: boolean): string | null {
  const [pointed, setPointed] = useState<string | null>(null);
  useEffect(() => {
    const root = table.current;
    if (!root || !on) { setPointed(null); return; }
    let over = slotOf(root.querySelector('[data-play-card]:hover'));
    const read = () => setPointed(over ?? slotOf(root.ownerDocument.activeElement));
    const pointer = (e: Event) => { over = e.type === 'pointerleave' ? null : slotOf(e.target); read(); };
    const events = [['pointerover', pointer], ['pointerleave', pointer], ['focusin', read], ['focusout', read]] as const;
    for (const [name, listen] of events) root.addEventListener(name, listen);
    read();
    return () => { for (const [name, listen] of events) root.removeEventListener(name, listen); };
  }, [table, on]);
  return pointed;
}

/** A line from each blocker to each attacker it blocks, a colour for each
 * attacker, drawn as the stack's arrows are. A creature in a pile has its
 * line to the pile. Pointing at or focusing a creature rings those it fights
 * and sets the other lines back. */
export function PlayBlockLines({ table, blocks }: { table: RefObject<HTMLElement | null>; blocks: readonly PlayBlock[] }) {
  const pointed = usePointed(table, blocks.length > 0);
  // An attacker keeps its colour as blocks come and go.
  const colors = useRef(new Map<string, number>());
  const attackers = new Set(blocks.map(({ attacker }) => attacker));
  for (const id of colors.current.keys()) if (!attackers.has(id)) colors.current.delete(id);
  for (const id of attackers) if (!colors.current.has(id)) {
    const used = [...colors.current.values()], free = COLORS.findIndex((_, i) => !used.includes(i));
    colors.current.set(id, free < 0 ? used.length % COLORS.length : free);
  }
  const key = blocks.length ? JSON.stringify([blocks, pointed]) : '';
  const drawn = useLineMarks(table, key, () => [pairMarks(table.current!, blocks.map(({ blocker, attacker }) => ({ from: blocker, to: attacker, color: COLORS[colors.current.get(attacker) ?? 0]! })), pointed)])[0];
  return drawn?.marks.length ? <PlayLines look="blocks" marks={drawn.marks} clear={drawn.clear} /> : null;
}

/** A thin line from each mana source to the source whose cost its mana pays; one of a pile has its line from the pile. */
export function PlayFundLines({ table, funds }: { table: RefObject<HTMLElement | null>; funds: readonly PlayFunding[] }) {
  const drawn = useLineMarks(table, funds.length ? JSON.stringify(funds) : '', () => [pairMarks(table.current!, funds.map((line) => ({ ...line, color: '#ffb347' })), null, true)])[0];
  return drawn?.marks.length ? <PlayLines look="funds" marks={drawn.marks} clear={drawn.clear} /> : null;
}

interface Pair { readonly from: string; readonly to: string; readonly color: string }
interface End { readonly ids: string; readonly box: Box }
interface Line { readonly from: End; readonly to: End; readonly color: string }

/** The part of a card in view: beside the card that overlaps it in its row, inside its scrolled mat. */
function seenPart({ slot, box }: NonNullable<ReturnType<typeof boardCard>>): DOMRect | null {
  const split = slot?.parentElement?.closest('[data-play-slot]'), mat = slot?.closest('[data-play-mat]')?.getBoundingClientRect();
  const cardOf = (el: Element | null | undefined) => el?.querySelector('[data-play-card]')?.getBoundingClientRect();
  const next = cardOf((split ?? slot)?.nextElementSibling), over = slot?.hasAttribute('data-edge') ? cardOf(slot.previousElementSibling) : undefined;
  const left = Math.max(box.left, mat?.left ?? -Infinity, over ? Math.min(over.right, box.right - 8) : -Infinity);
  const right = Math.min(box.right, mat?.right ?? Infinity, next && next.left > box.left && next.top < box.bottom ? next.left : Infinity);
  return right > left ? new DOMRect(left, box.top, right - left, box.height) : null;
}

/** The lines of `pairs`; `pay` for what pays for what: smaller heads, and over the cards of a row, as the bar lies under them. */
function pairMarks(root: HTMLElement, pairs: readonly Pair[], pointed: string | null, pay = false): { marks: LineMark[]; clear: Box[] } {
  const frame = root.getBoundingClientRect(), layout = root.querySelector('[data-play-layout]') ?? root;
  const local = (box: DOMRect): Box => ({ x: box.left - frame.left, y: box.top - frame.top, width: box.width, height: box.height });
  const ends = new Map<string, End | null>();
  const endOf = (id: string): End | null => {
    const known = ends.get(id);
    if (known !== undefined) return known;
    const found = boardCard(layout, id), box = found && seenPart(found);
    const end = found && box ? { ids: found.slot?.dataset.playIds ?? id, box: local(box) } : null;
    ends.set(id, end);
    return end;
  };
  // Several of a pile that go to one card share a line.
  const lines = new Map<string, Line>();
  for (const { from: start, to: end, color } of pairs) {
    const from = endOf(start), to = endOf(end), key = from && to && `${from.ids}>${to.ids}`;
    if (from && to && key && !lines.has(key)) lines.set(key, { from, to, color });
  }
  const all = [...lines], active = pointed !== null && all.some(([, { from, to }]) => from.ids === pointed || to.ids === pointed);
  const own = ({ from, to }: { from: End; to: End }) => from.ids === pointed || to.ids === pointed;
  const shown = !linesCrowded(all.map(([, { to }]) => to.ids)) ? all : active ? all.filter(([, line]) => own(line)) : [];
  // Heads on one edge of a card stand apart, in the order that keeps their lines from crossing: those of its own row
  // from its left side, the nearest first, those of the other rows as they stand, those from its right side, the farthest first.
  const middle = ({ box }: End) => box.x + box.width / 2, centre = ({ box }: End) => box.y + box.height / 2;
  const side = ({ from, to }: Line) => centre(to) < from.box.y ? 'up' : from.box.y + from.box.height < centre(to) ? 'down' : pay ? 'over' : 'under';
  const beside = (line: Line) => side(line) === 'under' || side(line) === 'over';
  const landsOnTop = (line: Line) => side(line) === 'down' || side(line) === 'over', leavesTop = (line: Line) => side(line) === 'up' || side(line) === 'over';
  const order = (line: Line): [number, number] => {
    const off = middle(line.from) - middle(line.to);
    return !beside(line) ? [1, off] : off < 0 ? [0, -off] : [2, -off];
  };
  const sharing = (line: Line) => shown.map(([, l]) => l).filter((l) => l.to.ids === line.to.ids && landsOnTop(l) === landsOnTop(line));
  const place = (line: Line) => {
    const heads = sharing(line).sort((a, b) => { const [i, x] = order(a), [j, y] = order(b); return i - j || x - y; });
    const width = line.to.box.width, step = Math.min(16, width * .8 / Math.max(1, heads.length - 1));
    return .5 + (heads.findIndex((l) => l.from === line.from) - (heads.length - 1) / 2) * step / width;
  };
  // A line leaves the middle of its edge, or beside the heads where others arrive on that edge.
  const leave = (line: Line) => !shown.some(([, l]) => l.to.ids === line.from.ids && landsOnTop(l) === leavesTop(line)) ? .5 : middle(line.to) < middle(line.from) ? .2 : .8;
  // The farther along its row, the higher a line runs over it; lower where lines between two close rows have to pass over them all.
  const apart = ({ from: { box: a }, to: { box: b } }: Line) => Math.max(a.y, b.y) - Math.min(a.y + a.height, b.y + b.height);
  const flat = Math.min(1, ...shown.flatMap(([, l]) => beside(l) ? [] : [Math.max(.3, (apart(l) - 8) / 30)])), along = shown.some(([, l]) => beside(l));
  const over = (line: Line) => {
    const far = Math.abs(middle(line.from) - middle(line.to));
    return Math.min(40, Math.max(12, far * .055)) * flat;
  };
  const marks = shown.map(([key, line]): LineMark => {
    const partner = line.from.ids === pointed ? line.to : line.from;
    return { key, color: line.color, ...toBlocked(line.from.box, line.to.box, { from: leave(line), to: place(line) }, pay ? { long: 8, over: over(line), high: along } : {}),
      ...(active && own(line) ? { ring: grow(partner.box, RING) } : active ? { back: true } : {}) };
  });
  // Lines pass behind every power/toughness, mark, mana symbol and number.
  const clear = !marks.length ? [] : [...layout.querySelectorAll<HTMLElement>('[data-play-field] :is([data-play-stats], [data-play-hidden], [data-play-fights] > :not([data-over]), [data-play-badges] > *, [data-play-paid] > *, [data-play-amount] > *)')]
    .map((mark) => mark.getBoundingClientRect()).filter((box) => box.width > 0).map((box) => local(box));
  return { marks, clear };
}
