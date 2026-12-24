import { useEffect, useRef, useState, type RefObject } from 'react';
import { grow, RING, toBlocked, type Box } from './play-arrows.ts';
import { decodeHandles } from './play-groups.ts';
import type { PlayBlock } from './play-model.ts';
import { boardCard, PlayLines, useLineMarks, type LineMark } from './PlayLines.tsx';

/** From this many lines on, only the pointed-at creature's show: more than
 * that at once can't be followed. */
const CROWDED = 9;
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
  const drawn = useLineMarks(table, key, () => [blockMarks(table.current!, blocks, pointed, colors.current)])[0];
  return drawn?.marks.length ? <PlayLines blocks marks={drawn.marks} clear={drawn.clear} /> : null;
}

interface End { readonly ids: string; readonly box: Box }

/** The part of a card in view: beside the card that overlaps it in its row, inside its scrolled mat. */
function seenPart({ slot, box }: NonNullable<ReturnType<typeof boardCard>>): DOMRect | null {
  const split = slot?.parentElement?.closest('[data-play-slot]'), mat = slot?.closest('[data-play-mat]')?.getBoundingClientRect();
  const cardOf = (el: Element | null | undefined) => el?.querySelector('[data-play-card]')?.getBoundingClientRect();
  const next = cardOf((split ?? slot)?.nextElementSibling), over = slot?.hasAttribute('data-edge') ? cardOf(slot.previousElementSibling) : undefined;
  const left = Math.max(box.left, mat?.left ?? -Infinity, over ? Math.min(over.right, box.right - 8) : -Infinity);
  const right = Math.min(box.right, mat?.right ?? Infinity, next && next.left > box.left && next.top < box.bottom ? next.left : Infinity);
  return right > left ? new DOMRect(left, box.top, right - left, box.height) : null;
}

function blockMarks(root: HTMLElement, blocks: readonly PlayBlock[], pointed: string | null, colors: ReadonlyMap<string, number>): { marks: LineMark[]; clear: Box[] } {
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
  // Several of a pile that fight one creature share a line.
  const lines = new Map<string, { from: End; to: End; color: string }>();
  for (const { blocker, attacker } of blocks) {
    const from = endOf(blocker), to = endOf(attacker), key = from && to && `${from.ids}>${to.ids}`;
    if (from && to && key && !lines.has(key)) lines.set(key, { from, to, color: COLORS[colors.get(attacker) ?? 0]! });
  }
  const all = [...lines], active = pointed !== null && all.some(([, { from, to }]) => from.ids === pointed || to.ids === pointed);
  const own = ({ from, to }: { from: End; to: End }) => from.ids === pointed || to.ids === pointed;
  const shown = all.length < CROWDED ? all : active ? all.filter(([, line]) => own(line)) : [];
  // Heads on one attacker stand apart, in the order their blockers stand.
  const middle = ({ box }: End) => box.x + box.width / 2;
  const place = (line: { from: End; to: End }) => {
    const beside = shown.filter(([, { to }]) => to.ids === line.to.ids).map(([, l]) => l).sort((a, b) => middle(a.from) - middle(b.from));
    const width = line.to.box.width, step = Math.min(16, width * .7 / beside.length);
    return .5 + (beside.findIndex((l) => l.from === line.from) - (beside.length - 1) / 2) * step / width;
  };
  const marks = shown.map(([key, line]): LineMark => {
    const partner = line.from.ids === pointed ? line.to : line.from;
    return { key, color: line.color, ...toBlocked(line.from.box, line.to.box, { from: .5, to: place(line) }),
      ...(active && own(line) ? { ring: grow(partner.box, RING) } : active ? { back: true } : {}) };
  });
  // Lines pass behind every power/toughness, mark and number.
  const clear = !marks.length ? [] : [...layout.querySelectorAll<HTMLElement>('[data-play-field] :is([data-play-stats], [data-play-hidden], [data-play-fights] > :not([data-over]), [data-play-badges] > *, [data-play-amount] > *)')]
    .map((mark) => mark.getBoundingClientRect()).filter((box) => box.width > 0).map((box) => local(box));
  return { marks, clear };
}
