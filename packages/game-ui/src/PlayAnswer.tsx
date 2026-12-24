import { useLayoutEffect, useRef, type RefObject } from 'react';
import { freeLane, type Lane } from './free-lane.ts';
import { FIT } from './play-fit.ts';
import { boardCard } from './PlayLines.tsx';
import type { PlayCard, PlayZone } from './play-model.ts';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayStackArrows, StackTop, stackName, useTopArt } from './PlayStack.tsx';
import styles from './PlayAnswer.module.css';

/** Room kept around it, in px, and how long the board's cards take to settle after a change. */
const GAP = 10, SETTLE_MS = 420;
/** What it never covers, besides its targets: cards and seats to choose, the hand, the bar, and what lies beside them. */
const CLEAR = '[data-play-field] [data-candidate], [data-play-hand] [data-play-slot], [data-play-prompt] [data-play-keep], [data-play-pool], [data-play-seats], [data-play-rail], [data-cast-list]';
/** Cards that can be clicked but are not marked, such as lands for mana: covered only when no other place is left. */
const QUIET = '[data-play-field] [data-quiet]';
/** Every other card in play, on the other players' mats too: covered only when no place is free of them. */
const CARDS = '[data-play-field] [data-play-card]';
/** Its shapes in order: as it is, with a low banner, and that one wider and so shorter. Its words are always whole. */
const SHAPES = ['', 'low', 'wide'];

/** The stack's top object while the viewer may answer it: the stack section's
 * top, standing open by itself at the field's top right with a line to what it
 * targets. It takes no focus and no key. It takes a
 * lower shape where that finds more room, and with none for any it stays away. */
export function PlayAnswer({ table, layout, zone, card, lines, onClose, onOpen }: {
  table: RefObject<HTMLElement | null>;
  layout: RefObject<HTMLElement | null>;
  zone: PlayZone;
  /** The stack's top object. */
  card: PlayCard;
  /** Draw its target lines; not while the stack button's preview draws its own. */
  lines: boolean;
  /** The viewer puts it away. */
  onClose: () => void;
  /** Opens the whole stack. */
  onOpen: () => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const { art, onBroken } = useTopArt(card);
  const targets = card.onStack?.targets ?? [];
  const place = useRef(() => {});
  // The object and the players' mats it was placed for, and since when: once the cards rest it moves only off what the viewer needs.
  const placed = useRef({ on: '', at: 0 });
  place.current = () => {
    const element = root.current, frame = layout.current;
    if (!element || !frame) return;
    const now = performance.now(), on = `${card.id} ${frame.querySelectorAll('[data-opponent-mat]').length}`, fresh = placed.current.on !== on;
    if (fresh) placed.current = { on, at: now };
    stand(element, frame, targets.flatMap((target) => target.card && !target.gone ? [target.card] : []), fresh ? 'fresh' : now - placed.current.at > SETTLE_MS + 100 ? 'rests' : 'settles');
  };
  // After every render, as the board may have changed under it, and once the cards have glided to rest.
  useLayoutEffect(() => {
    place.current();
    const timer = setTimeout(() => place.current(), SETTLE_MS);
    return () => clearTimeout(timer);
  });
  useLayoutEffect(() => {
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(() => place.current()) : null;
    for (const element of [root.current, layout.current, ...layout.current?.querySelectorAll('[data-play-field], [data-play-hand], [data-play-prompt]') ?? []]) if (element) observer?.observe(element);
    return () => observer?.disconnect();
  }, [layout]);
  // The row of what others cast may still show this very card: it moves here.
  useLayoutEffect(() => { if (root.current && layout.current) arrive(root.current, layout.current, card.id); }, [card.id, layout]);
  const under = zone.cards.length - 1;
  return <>
    <div ref={root} className={styles.answer} role="group" aria-label={`Top of the stack: ${stackName(card)}`} data-play-answer="">
      <StackTop card={card} zone={zone.id} art={art} onBroken={onBroken} />
      <button type="button" className={styles.close} aria-label={`Close ${stackName(card)}`} title="Close" onMouseDown={(e) => e.preventDefault()} onClick={onClose}><PlayIcon name="close" /></button>
      {under > 0 && <button type="button" className={styles.under} title="Open the stack" onMouseDown={(e) => e.preventDefault()} onClick={onOpen}>{under} more under it</button>}
    </div>
    {lines && <PlayStackArrows table={table} source={root} cards={zone.cards} shown={[card.id]} />}
  </>;
}

/** Puts it at the free place nearest the field's top right. Open, it stays where it is: while the cards settle as long as
 * it covers none, and then as long as it covers nothing the viewer may choose or needs. */
function stand(element: HTMLElement, frame: HTMLElement, targets: readonly string[], state: 'fresh' | 'settles' | 'rests') {
  const outer = frame.getBoundingClientRect(), base = element.offsetParent?.getBoundingClientRect() ?? outer;
  const rail = frame.querySelector('[data-play-rail]')?.getBoundingClientRect(), seats = frame.querySelector('[data-play-seats]')?.getBoundingClientRect();
  const right = (rail?.width ? rail.left : outer.right) - GAP, top = (seats?.height ? seats.bottom : outer.top) + GAP;
  const area: Lane = { x: outer.left + FIT.pad, y: top, w: right - outer.left - FIT.pad, h: outer.bottom - top };
  const boxes = (select: string) => [...frame.querySelectorAll(select)].map((el) => el.getBoundingClientRect());
  const grown = (all: readonly DOMRect[]) => all.filter((box) => box.width > 0).map((box): Lane => ({ x: box.left - GAP, y: box.top - GAP, w: box.width + 2 * GAP, h: box.height + 2 * GAP }));
  const must = grown([...boxes(CLEAR), ...targets.flatMap((id) => boardCard(frame, id)?.box ?? [])]), quiet = [...must, ...grown(boxes(QUIET))], every = [...quiet, ...grown(boxes(CARDS))];
  if (state !== 'fresh' && !element.hasAttribute('data-away')) {
    const x = parseFloat(element.style.left) + base.left, y = parseFloat(element.style.top) + base.top, w = element.offsetWidth, h = element.offsetHeight;
    const inside = x >= area.x && y >= area.y && x + w <= right + 1 && y + h <= area.y + area.h;
    if (inside && !(state === 'rests' ? must : every).some((b) => b.x < x + w && b.x + b.w > x && b.y < y + h && b.y + b.h > y)) return;
  }
  element.removeAttribute('data-away');
  for (const blocks of [every, quiet, must]) for (const shape of SHAPES) {
    element.dataset.shape = shape;
    const w = element.offsetWidth, h = element.offsetHeight, lane = freeLane(area, blocks, { w, h }, (at) => 1 / (1 + right - at.x - at.w + at.y - top));
    if (!lane) continue;
    element.style.left = `${lane.x + lane.w - w - base.left}px`;
    element.style.top = `${lane.y - base.top}px`;
    return;
  }
  element.setAttribute('data-away', '');
}

/** It comes from the card's place in the row over the felt when that still shows it, else it fades in where it stands. */
function arrive(element: HTMLElement, frame: HTMLElement, id: string) {
  if (element.hasAttribute('data-away') || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const shown = frame.querySelector<HTMLElement>(`[data-cast-row] [data-cast="${CSS.escape(id)}"]`), from = shown?.getBoundingClientRect(), to = element.getBoundingClientRect();
  if (!shown || !from?.width) { element.animate([{ opacity: 0, transform: 'translateY(-.5rem)' }, { opacity: 1, transform: 'none' }], { duration: 160, easing: 'ease-out' }); return; }
  shown.style.visibility = 'hidden';
  element.animate([{ transform: `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${from.width / to.width})`, transformOrigin: 'top left' }, { transform: 'none', transformOrigin: 'top left' }],
    { duration: 260, easing: 'cubic-bezier(.2, .7, .3, 1)' });
}
