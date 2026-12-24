import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent as KeyEvent, type PointerEvent } from 'react';
import { FLOW_EASE, FLOW_MS } from './bar-flow.ts';
import { PlayFaceView, useTextFace } from './PlayCardFace.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { seatStyle, stackLine, StackRow } from './PlayStack.tsx';
import { usePlay } from './play-context.ts';
import { writing } from './play-dismiss.ts';
import type { PlayCard } from './play-model.ts';
import { TableBarIcon } from './TableBar.tsx';
import { TableMenu, useTableMenu } from './TableMenu.tsx';
import styles from './CenterStage.module.css';

/** A labelled destination on the stage. Ordered rows number their cards
 * and name their first ("Next draw"); `max` caps how many cards it takes:
 * the decision's own count, never a rule. */
export interface LibraryRow {
  readonly id: string;
  readonly label: string;
  /** The pick's word: "Bottom", "Top". */
  readonly short: string;
  /** Its move key, lower case. */
  readonly key: string;
  readonly ordered: boolean;
  readonly first?: string | undefined;
  readonly last?: string | undefined;
  readonly max?: number | undefined;
  /** A lone card's move into this row, as a bar action: "Put on bottom". */
  readonly put?: string | undefined;
  /** Every card's move into this row in one step, as a bar action of a larger look (placeAll). */
  readonly all?: string | undefined;
}
/** Each row's cards, in order. */
export type LibraryPlacement = Readonly<Record<string, readonly string[]>>;

/** A slide cut short starts its next one already moving, so it never pauses. */
const CARRY_EASE = 'cubic-bezier(.3,.6,0,1)';
/** Cards slide unless the reader asked for less motion. */
const moves = (el: HTMLElement) => typeof el.animate === 'function' && !el.ownerDocument.defaultView?.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

/** A text face's rules shrink to this size, in px, before the stage widens its
 * text faces (`data-wide`), and then to the least. */
const TEXT_READABLE = 10, TEXT_LEAST = 7;
/** Sizes the stage to its words, so none is cut: the cards take the height
 * the tallest note leaves, and each text face shrinks until its rules fit. */
function fitWords(stage: HTMLElement, squeeze: { current: Squeeze | null }, menus: boolean) {
  const notes = [...stage.querySelectorAll<HTMLElement>('[data-stage-note]')].map((note) => note.offsetHeight);
  stage.style.setProperty('--game-stage-note', `${Math.max(0, ...notes)}px`);
  squeeze.current = fitHeight(stage, squeeze.current, menus);
  const faces = [...stage.querySelectorAll<HTMLElement>('[data-stage-card] [data-face]')];
  const fit = (least: number) => faces.map((face) => {
    const rules = face.querySelector('[data-play-rules]'), over = () => !!rules && rules.scrollHeight > rules.clientHeight;
    face.style.fontSize = '';
    for (let size = parseFloat(getComputedStyle(face).fontSize); over() && size > least;) face.style.fontSize = `${size = Math.max(least, size - .5)}px`;
    return !over();
  }).every(Boolean);
  delete stage.dataset.wide;
  if (!fit(TEXT_READABLE)) { stage.dataset.wide = ''; fit(TEXT_LEAST); }
}

/** The narrowest a card shrinks to, in px, so the rows fit over the bar. */
const CARD_LEAST = 56;
/** Cards to order narrower than this, by the stage's type size, are listed. */
const LIST_UNDER = 9;
/** How far the stage has closed up to fit its box: kept while the box, the
 * count of cards and their kind of pick are, so no card resizes as they change rows. */
interface Squeeze { readonly box: string; tight: boolean; cap: number | null; scroll: boolean }
/** Keeps rows of cards over the bar and under the table's top: what the box
 * cannot hold rises over the seats, then closes up, shrinks and scrolls. */
function fitHeight(stage: HTMLElement, was: Squeeze | null, menus: boolean): Squeeze {
  const head = parseFloat(getComputedStyle(stage).getPropertyValue('--game-stage-head')) || 0;
  const listed = stage.hasAttribute('data-list');
  const key = [stage.clientWidth, stage.clientHeight - (was?.scroll ? head : 0), head, stage.style.getPropertyValue('--game-stage-n'), menus, listed].join();
  const now: Squeeze = was?.box === key ? was : { box: key, tight: false, cap: null, scroll: false };
  const show = () => {
    stage.toggleAttribute('data-tight', now.tight);
    stage.toggleAttribute('data-scroll', now.scroll);
    if (now.cap === null) stage.style.removeProperty('--game-stage-cap'); else stage.style.setProperty('--game-stage-cap', `${now.cap}px`);
  };
  show();
  const first = stage.querySelector<HTMLElement>(':scope > h2'), row = stage.querySelector<HTMLElement>(':scope > [role="group"]'), card = stage.querySelector<HTMLElement>('[data-face]');
  const over = () => !!first && !!row && row.offsetTop + row.offsetHeight - first.offsetTop > stage.clientHeight + head + 1;
  if (now.scroll || !over()) return now;
  now.tight = true;
  show();
  for (let size = now.cap ?? card?.offsetWidth ?? 0; !listed && size > CARD_LEAST && over();) { now.cap = size = Math.max(CARD_LEAST, size - 2); show(); }
  now.scroll = over();
  show();
  return now;
}

/** Whether three buttons of words under each card would take more lines of
 * cards than the cards alone do: a menu picks then. `em` is the buttons'
 * width by the type's size, last measured as they showed. */
function crowded(stage: HTMLElement, em: { current: number }): boolean {
  const row = stage.querySelector<HTMLElement>(':scope > [role="group"]'), cards = row ? [...row.children] as HTMLElement[] : [];
  const font = parseFloat(getComputedStyle(stage).fontSize), pick = cards[0]?.querySelector<HTMLElement>('[role="group"]'), face = cards[0]?.querySelector<HTMLElement>('[data-face]');
  if (!row || !face) return false;
  if (pick) em.current = pick.offsetWidth / font;
  const css = getComputedStyle(row), gap = parseFloat(css.columnGap) || 0, room = parseFloat(css.maxInlineSize) || stage.clientWidth;
  // Less the half px a rounded width may be over.
  const card = face.offsetWidth - .5, lines = (width: number) => Math.ceil(cards.length / Math.max(1, Math.floor((room + gap) / (width + gap))));
  return lines(Math.max(card, em.current * font - .6 * gap)) > lines(card);
}

/** Whether cards in one row each would be too narrow to read. */
function narrow(stage: HTMLElement): boolean {
  const row = stage.querySelector<HTMLElement>(':scope > [role="group"]');
  if (!row) return false;
  const css = getComputedStyle(row), gap = parseFloat(css.columnGap) || 0, room = parseFloat(css.maxInlineSize) || stage.clientWidth;
  const n = Number(stage.style.getPropertyValue('--game-stage-n')) || 1;
  return (room - (n - 1) * gap) / n < LIST_UNDER * parseFloat(getComputedStyle(stage).fontSize);
}

/** Scrolls a list, and nothing around it, until a row shows whole. */
function reveal(item: HTMLElement) {
  const list = item.parentElement!, top = item.offsetTop, end = top + item.offsetHeight;
  if (top < list.scrollTop) list.scrollTop = top;
  else if (end > list.scrollTop + list.clientHeight) list.scrollTop = end - list.clientHeight;
}
/** Px from a list's edge where a drag scrolls it. */
const DRAG_EDGE = 28, DRAG_STEP = 8;

/** Px a press travels before it drags rather than inspects. */
const DRAG_FROM = 5;

interface Drag {
  readonly id: string;
  readonly row: string;
  readonly pointer: number;
  readonly x: number;
  readonly y: number;
  readonly box: DOMRect;
  /** The placement when the press began, restored on cancel. */
  readonly start: LibraryPlacement;
  /** Set once the press has travelled: the row's slot centres, and where the ghost is. */
  readonly moved?: { readonly slots: readonly number[]; readonly dx: number; readonly dy: number };
}

/** Cards to choose among, up to `max`; at most one swaps the choice. With
 * `rows`, whole groups: `ids` are theirs. */
export interface StageChoose {
  /** What stands may stay (a copy's old target): no card starts with the focus, so Space is the bar's. */
  readonly rests?: boolean | undefined;
  readonly ids: readonly string[];
  readonly max: number;
  readonly chosen: readonly string[];
  readonly onChoose: (chosen: readonly string[]) => void;
  /** Cards shown beside the choices that the decision may not take: they dim and inspect. */
  readonly off?: ReadonlySet<string> | undefined;
}

/** The cards as they stand in one line of several rows: one that changes row keeps its place, so
 * the buttons under the others never move. New cards stand row by row, as do the
 * cards of a row whose own order changed (or that a drag holds), in the places that row has. */
function standing(was: { readonly ids: readonly string[]; readonly placement: LibraryPlacement } | null, rows: readonly (readonly [LibraryRow, readonly string[]])[], held: string | undefined): readonly string[] {
  const all = rows.flatMap(([, ids]) => ids);
  if (!was || was.ids.length !== all.length || !all.every((id) => was.ids.includes(id))) return all;
  return rows.reduce((line, [row, ids]) => {
    const before = was.placement[row.id] ?? [];
    if (row.id !== held && (before.join() === ids.join() || before.length !== ids.length || !ids.every((id) => before.includes(id)))) return line;
    let next = 0;
    return line.map((id) => ids.includes(id) ? ids[next++]! : id);
  }, was.ids);
}

const NO_ROWS: readonly LibraryRow[] = [];
const NOWHERE: LibraryPlacement = {};
/** Rows past this many pick from a menu, not a row of buttons. */
const PICK_BUTTONS = 3;

/** A decision's cards centred over the table (PlayTable's `stage`), in
 * the rows the host gives (the decision's own destinations, counts and
 * order), or, with `choose`, each with a Choose toggle. One card shows
 * large with its source, moved from the bar when every row has a `put`;
 * otherwise each card shows its place ("Next draw", "Bottom 2") and a
 * pick of row. A card in an ordered row reorders within
 * it by drag or, focused, by ←/→, and a row's key moves it there, without
 * moving it on the stage; each move is announced. A click inspects the card in the table's preview, and
 * Space stays the bar's; with `choose` both choose the card, as its Choose
 * button does, and once it is chosen Space is the bar's again.
 * Stack objects to order that would be too narrow as cards are a list of the
 * stack's rows, each with its words once, moved by drag or ↑/↓.
 * With `grouped`, each row shows as its own labelled group, an empty one
 * as an empty slot; its pick buttons move a card between them. With `choose`
 * and `rows`, the groups are the choice: a click anywhere in one, or its key,
 * chooses it whole, an empty one too.
 * It holds no rules and sends nothing: the host answers from the
 * placement or the chosen cards. */
export function CenterStage({ title, source, detail, card, copies = () => 1, onSplit, rows = NO_ROWS, placement = NOWHERE, onChange = () => {}, choose, busy, stacked, owners, grouped: moved = false }: {
  readonly title: string;
  /** What is asking, such as the trigger's card. */
  readonly source?: string | null | undefined;
  /** What the choice does beyond its title ("The other pile goes to the graveyard."). */
  readonly detail?: string | null | undefined;
  readonly card: (id: string) => PlayCard;
  /** How many alike cards `id` stands for (1), in an ordered row each taking a place; `onSplit` parts them. */
  readonly copies?: ((id: string) => number) | undefined;
  readonly onSplit?: ((id: string) => void) | undefined;
  readonly busy?: boolean | undefined;
  /** The cards are stack objects (triggers to order, spells to target):
   * each shows its kind (a text face has it) and its whole stack line under it. */
  readonly stacked?: boolean | undefined;
  /** Several players may have put them there: each says whose it is. */
  readonly owners?: boolean | undefined;
} & ({
  readonly rows: readonly LibraryRow[];
  readonly placement: LibraryPlacement;
  readonly onChange: (next: LibraryPlacement) => void;
  readonly choose?: undefined;
  readonly grouped?: boolean | undefined;
} | { readonly choose: StageChoose; readonly rows?: readonly LibraryRow[]; readonly placement?: LibraryPlacement; readonly onChange?: undefined; readonly grouped?: undefined })) {
  const play = usePlay(), notes = useId();
  const listed = rows.map((row) => [row, placement[row.id] ?? []] as const);
  // Groups chosen whole, or ones cards move between.
  const whole = !!choose && rows.length > 0, grouped = whole || moved;
  const count = choose && !whole ? choose.ids.length : listed.reduce((n, [, ids]) => n + ids.length, 0);
  // An empty group keeps a card's room, so it reads as a pile; the room
  // stays when it fills, so no card resizes as piles change.
  const slots = whole ? listed.reduce((n, [, ids]) => n + Math.max(1, ids.length), 0) : grouped ? count + 1 : count;
  const single = slots === 1;
  // One card whose every row is a move on the bar: the stage only shows it.
  const fixed = single && rows.every((row) => !!row.put);
  const box = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef(drag);
  dragRef.current = drag;
  const [said, setSaid] = useState('');
  const refocus = useRef<string | null>(null);

  // Opening puts focus on the first card, one it may take if any, so the keys work at once.
  const rests = !!choose?.rests;
  useEffect(() => { if (!writing(box.current?.ownerDocument)) (rests ? box.current : box.current?.querySelector<HTMLElement>('[data-stage-card]:not([data-off]) [data-face]') ?? box.current?.querySelector<HTMLElement>('[data-face]'))?.focus({ preventScroll: true }); }, []);
  // Before paint, and before the slides below read where cards stand. A drag
  // changes no words.
  const squeeze = useRef<Squeeze | null>(null), pickEm = useRef(0);
  const [menus, setMenus] = useState(false);
  const trio = rows.length === PICK_BUTTONS && !grouped && !choose;
  const listable = !!stacked && !choose && rows.length === 1 && !!rows[0]!.ordered;
  const [list, setList] = useState(false);
  const fit = (el: HTMLElement) => {
    if (trio) setMenus(crowded(el, pickEm));
    if (listable) setList(narrow(el));
    fitWords(el, squeeze, menus);
  };
  const refit = useRef(fit);
  refit.current = fit;
  useLayoutEffect(() => { if (box.current && !drag?.moved) fit(box.current); });
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver !== 'function') return;
    const sizes = new ResizeObserver(() => refit.current(el));
    sizes.observe(el);
    return () => sizes.disconnect();
  }, []);
  // Each card slides from where it was painted (FLIP), a slide under way
  // included, so a second move never restarts from the first's end; a card
  // let go slides from where its drag left it. Read during render, as the
  // cards stood before this commit moves them. Only a change of order moves
  // them: the stage settling in or resizing does not.
  const painted = useRef<{ cards: Map<string, DOMRect>; ghost: { id: string; rect: DOMRect } | null } | null>(null);
  const stood = useRef<{ readonly ids: readonly string[]; readonly placement: LibraryPlacement } | null>(null);
  const line = choose || grouped ? [] : standing(stood.current, listed, drag?.moved && drag.row);
  useLayoutEffect(() => { stood.current = { ids: line, placement }; });
  const order = choose ? choose.ids.join() : !grouped ? line.join() : listed.map(([row, ids]) => `${row.id}:${ids.join()}`).join('|');
  const ordered = useRef(order);
  const element = box.current;
  if (element && moves(element)) {
    const cards = new Map<string, DOMRect>();
    for (const item of element.querySelectorAll<HTMLElement>('[data-stage-card]')) cards.set(item.dataset.stageCard!, item.getBoundingClientRect());
    const held = element.querySelector<HTMLElement>('[data-ghost]');
    painted.current = { cards, ghost: held ? { id: held.dataset.ghost!, rect: held.getBoundingClientRect() } : null };
  }
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const was = painted.current;
    painted.current = null;
    const dropped = was?.ghost && !el.querySelector('[data-ghost]') ? was.ghost : null;
    if (order !== ordered.current || dropped) {
      ordered.current = order;
      if (was && moves(el)) for (const item of el.querySelectorAll<HTMLElement>('[data-stage-card]')) {
        const id = item.dataset.stageCard!;
        let carried = false;
        for (const a of item.getAnimations()) if (a.id === 'stage-flow') { carried ||= a.playState === 'running'; a.cancel(); }
        // Centre to centre: the drag tilts and scales its copy.
        const face = dropped?.id === id ? item.querySelector('[data-face]')?.getBoundingClientRect() : null;
        const from = face ? dropped!.rect : was.cards.get(id), to = face ?? item.getBoundingClientRect();
        if (!from) continue;
        const dx = from.left + from.width / 2 - (to.left + to.width / 2), dy = from.top + from.height / 2 - (to.top + to.height / 2);
        if (Math.abs(dx) > .5 || Math.abs(dy) > .5)
          item.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], { duration: FLOW_MS, easing: carried ? CARRY_EASE : FLOW_EASE, id: 'stage-flow' });
      }
    }
    // A reorder moves the held card's node, which drops its pointer capture:
    // take it back, or a release off every card never ends the drag.
    const held = dragRef.current, hand = held && el.querySelector<HTMLElement>(`[data-stage-card="${CSS.escape(held.id)}"] [data-face]`);
    if (held && hand?.setPointerCapture && !hand.hasPointerCapture(held.pointer)) try { hand.setPointerCapture(held.pointer); } catch { /* the pointer is gone */ }
    const id = refocus.current;
    refocus.current = null;
    const moved = id ? el.querySelector<HTMLElement>(`[data-stage-card="${CSS.escape(id)}"]`) : null;
    moved?.querySelector<HTMLElement>('[data-face]')?.focus({ preventScroll: true });
    if (list && moved) reveal(moved);
  });

  const rowOf = (id: string) => rows.find((row) => placement[row.id]?.includes(id))!;
  const room = (row: LibraryRow, id: string) => row.max === undefined || rowOf(id) === row || (placement[row.id]?.length ?? 0) < row.max;
  const named = (id: string) => `${card(id).face.name}${copies(id) > 1 ? ` ×${copies(id)}` : ''}`;
  /** A card's places in its row, counted from 1: a pile's are several ("Resolves 5–26"). */
  const places = (list: readonly string[], index: number) => {
    const from = list.slice(0, index).reduce((n, id) => n + copies(id), 1), to = from + copies(list[index]!) - 1;
    return to > from ? `${from}–${to}` : `${from}`;
  };
  const place = (row: LibraryRow, index: number) => !row.ordered ? row.short : index === 0 && row.first && copies(placement[row.id]![0]!) === 1 ? row.first : `${row.short} ${places(placement[row.id]!, index)}`;
  function announce(next: LibraryPlacement, id: string) {
    const row = rows.find((r) => next[r.id]?.includes(id))!, list = next[row.id]!;
    setSaid(`${named(id)}, ${row.ordered ? `${row.short} ${places(list, list.indexOf(id))} of ${list.reduce((n, x) => n + copies(x), 0)}` : row.short}`);
  }
  function put(id: string, row: LibraryRow, at?: number) {
    if (busy || !room(row, id)) return;
    const next: Record<string, string[]> = Object.fromEntries(rows.map((r) => [r.id, (placement[r.id] ?? []).filter((x) => x !== id)]));
    const list = next[row.id]!;
    list.splice(at ?? list.length, 0, id);
    refocus.current = id;
    onChange(next);
    announce(next, id);
  }

  function toggle(id: string) {
    if (!choose || busy) return;
    const on = choose.chosen.includes(id);
    const next = on ? choose.chosen.filter((x) => x !== id) : choose.max === 1 ? [id] : choose.chosen.length < choose.max ? [...choose.chosen, id] : null;
    if (!next) return;
    choose.onChoose(next);
    setSaid(`${whole ? rows.find((row) => row.id === id)!.label : card(id).face.name}, ${on ? 'not chosen' : 'chosen'}`);
  }

  function key(e: KeyEvent<HTMLElement>, id: string) {
    if (fixed || choose || e.ctrlKey || e.metaKey || e.altKey) return;
    const row = rowOf(id), ids = placement[row.id]!, at = ids.indexOf(id);
    const step = e.key === 'ArrowLeft' || (list && e.key === 'ArrowUp') ? -1 : e.key === 'ArrowRight' || (list && e.key === 'ArrowDown') ? 1 : 0;
    const to = rows.find((r) => r.key === e.key.toLowerCase());
    const end = row.ordered ? e.key === 'Home' ? 0 : e.key === 'End' ? ids.length - 1 : -1 : -1;
    if (end >= 0) { if (end !== at) put(id, row, end); }
    else if (step && row.ordered) { if (at + step >= 0 && at + step < ids.length) put(id, row, at + step); }
    else if (to && !step) { if (to !== row) put(id, to); }
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** A group's key chooses it. Like a click, it leaves focus on the row, so
   * the next Space is the bar's and the next key still the stage's. */
  function groupKey(e: KeyEvent<HTMLElement>) {
    const to = e.ctrlKey || e.metaKey || e.altKey ? undefined : rows.find((r) => r.key === e.key.toLowerCase());
    if (!to) return;
    if (!choose!.chosen.includes(to.id)) toggle(to.id);
    e.currentTarget.focus({ preventScroll: true });
    e.preventDefault();
    e.stopPropagation();
  }

  // A drag's release clicks the card too: that click does not inspect it.
  const dragged = useRef(false);
  function down(e: PointerEvent<HTMLElement>, id: string) {
    const row = rowOf(id);
    if (e.button !== 0 || single || choose || busy || drag || !row.ordered || (placement[row.id]?.length ?? 0) < 2) return;
    dragged.current = false;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    setDrag({ id, row: row.id, pointer: e.pointerId, x: e.clientX, y: e.clientY, box: e.currentTarget.getBoundingClientRect(), start: placement });
  }
  function travel(e: PointerEvent<HTMLElement>) {
    const d = drag;
    if (!d || e.pointerId !== d.pointer) return;
    const dx = e.clientX - d.x, dy = e.clientY - d.y, ids = placement[d.row] ?? [];
    let slots = d.moved?.slots;
    if (!slots) {
      if (Math.hypot(dx, dy) < DRAG_FROM) return;
      play.hover(null, null);
      slots = ids.map((id) => {
        const at = cardAt(id).getBoundingClientRect();
        return at.left + at.width / 2;
      }).sort((a, b) => a - b);
    }
    setDrag({ ...d, moved: { slots, dx, dy } });
    pointerY.current = e.clientY;
    if (list) follow(d, e.clientY);
    else shift(d, slots.reduce((best, x, j) => Math.abs(x - e.clientX) < Math.abs(slots[best]! - e.clientX) ? j : best, 0));
  }
  const cardAt = (id: string) => box.current!.querySelector<HTMLElement>(`[data-stage-card="${CSS.escape(id)}"]`)!;
  /** Moves the dragged card to a place in its row. */
  function shift(d: Drag, to: number) {
    const ids = placement[d.row] ?? [];
    if (ids.indexOf(d.id) === to) return;
    const next = ids.filter((x) => x !== d.id);
    next.splice(to, 0, d.id);
    onChange({ ...placement, [d.row]: next });
  }
  /** In a list its place is how many other rows' middles lie above the pointer. */
  function follow(d: Drag, clientY: number) {
    const column = cardAt(d.id).parentElement!, y = clientY - column.getBoundingClientRect().top + column.scrollTop;
    shift(d, (placement[d.row] ?? []).filter((id) => id !== d.id && cardAt(id).offsetTop + cardAt(id).offsetHeight / 2 < y).length);
  }
  function up(e: PointerEvent<HTMLElement>) {
    const d = drag;
    if (!d || e.pointerId !== d.pointer) return;
    dragged.current = !!d.moved;
    setDrag(null);
    if (d.moved) announce(placement, d.id);
  }
  function cancel() {
    const d = dragRef.current;
    if (!d) return;
    setDrag(null);
    if (d.moved) onChange(d.start);
  }
  // Esc puts a drag back where it began, before the table's Esc sees it.
  const moving = !!drag?.moved;
  useEffect(() => {
    if (!moving) return;
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); cancel(); } };
    addEventListener('keydown', esc, true);
    return () => removeEventListener('keydown', esc, true);
  }, [moving]); // eslint-disable-line react-hooks/exhaustive-deps

  // A drag held at the list's edge scrolls it frame by frame, its row following.
  const pointerY = useRef(0), scroll = useRef(() => {});
  scroll.current = () => {
    if (!drag || !box.current) return;
    const column = cardAt(drag.id).parentElement!, edge = column.getBoundingClientRect(), was = column.scrollTop;
    column.scrollTop += pointerY.current < edge.top + DRAG_EDGE ? -DRAG_STEP : pointerY.current > edge.bottom - DRAG_EDGE ? DRAG_STEP : 0;
    if (column.scrollTop !== was) follow(drag, pointerY.current);
  };
  useEffect(() => {
    if (!moving || !list) return;
    let frame = requestAnimationFrame(function step() { scroll.current(); frame = requestAnimationFrame(step); });
    return () => cancelAnimationFrame(frame);
  }, [moving, list]);

  const { textFace, onFail } = useTextFace(), textOnly = (shown: PlayCard) => textFace(shown.face);
  // Notes that only repeat what every text face already says are left out.
  const told = (shown: PlayCard) => textOnly(shown) && !shown.onStack?.targets?.length && shown.onStack?.lines?.join(' · ') === shown.face.text;
  const noted = stacked && !list && !(choose ? choose.ids : listed.flatMap(([, ids]) => ids)).every((id) => !owners && told(card(id)));

  const asMenu = rows.length > PICK_BUTTONS || (trio && menus);
  const entry = (id: string, shown: PlayCard, at: string) => <>
    <span className={styles.place}>{at}</span>
    <span id={`${notes}${id}`} className={styles.what}><StackRow card={shown} count={copies(id)} /></span>
  </>;
  const item = (id: string, row: LibraryRow | null, index: number, lower: boolean) => {
    const shown = card(id), ordered = !!row?.ordered && !single, picks = row && !fixed && !whole && rows.length > 1;
    const chosen = !!choose?.chosen.includes(whole ? row!.id : id), off = !!choose?.off?.has(id), line = noted ? stackLine(shown) : null, describedBy = choose && noted ? `${notes}${id}` : undefined;
    return <div key={id} className={styles.item} data-stage-card={id} data-lower={lower || undefined}
      data-dragging={drag?.moved && drag.id === id || undefined} data-off={off || undefined}>
      {row && !fixed && !grouped && !list && <span className={styles.place} data-stage-words="">{place(row, index)}</span>}
      <button type="button" className={list ? styles.entry : styles.card} data-face="" data-leaves-space={choose && !chosen ? undefined : ''} data-text={textOnly(shown) || undefined} data-chosen={chosen || undefined}
        aria-label={!row || fixed ? named(id) : `${named(id)}, ${place(row, index)}`}
        aria-describedby={list ? `${notes}${id}` : describedBy}
        aria-roledescription={ordered ? 'reorderable card' : undefined}
        aria-keyshortcuts={!row || fixed ? undefined : [...ordered ? [...list ? ['ArrowUp', 'ArrowDown'] : ['ArrowLeft', 'ArrowRight'], 'Home', 'End'] : [], ...rows.length > 1 ? rows.map((r) => r.key.toUpperCase()) : []].join(' ') || undefined}
        onPointerEnter={(e) => { if (!drag) play.hover(shown, e.currentTarget); }} onPointerLeave={() => play.hover(null, null)}
        onPointerDown={(e) => down(e, id)} onPointerMove={travel} onPointerUp={up} onPointerCancel={cancel}
        onClick={(e) => {
          if (!dragged.current && !drag?.moved) {
            // With groups chosen whole, the click is the group's.
            if (!choose || off) play.inspect(shown, e.currentTarget); else if (!whole) toggle(id);
          }
          dragged.current = false;
        }} onKeyDown={(e) => key(e, id)}>
        {list ? entry(id, shown, place(row!, index)) : <>
          <PlayFaceView face={shown.face} textOnly={textOnly(shown)} priority="high" onFail={onFail} />
          {copies(id) > 1 && <span className={styles.count} aria-hidden="true">×{copies(id)}</span>}
        </>}
      </button>
      {noted && <span id={`${notes}${id}`} className={styles.note} data-stage-note="" data-stage-words="">
        {owners && shown.onStack ? <><b className={styles.owner} style={seatStyle(shown.onStack.tone)}>{shown.onStack.controller}</b>
          <span>{shown.onStack.kind === 'trigger' ? 'Trigger' : shown.onStack.kind === 'ability' ? 'Ability' : shown.face.typeLine}</span></>
          : !textOnly(shown) && <span>{shown.face.typeLine}</span>}
        {line && <span className={styles.line}>{line}</span>}
      </span>}
      {picks && asMenu && <RowMenu name={shown.face.name} row={row} words={rows.map((to) => to.short)} rows={rows.filter((to) => room(to, id))} busy={busy}
        onPick={(to) => { if (to !== row) put(id, to); }} />}
      {picks && !asMenu && <span className={styles.pick} data-stage-words="" role="group" aria-label={`${shown.face.name}: put on`}>
        {rows.map((to) => <button key={to.id} type="button" aria-pressed={to === row} disabled={busy || !room(to, id)}
          onClick={() => { if (to !== row) put(id, to); }}><Word word={to.short} /></button>)}
      </span>}
      {copies(id) > 1 && onSplit && <span className={styles.pick} data-stage-words="">
        <button type="button" aria-label={`Split ${named(id)}`} disabled={busy} onClick={() => { refocus.current = id; onSplit(id); }}><Word word="Split" /></button>
      </span>}
      {choose && !whole && <span className={styles.pick} data-stage-words="">
        <button type="button" data-leaves-space={chosen ? '' : undefined} aria-pressed={chosen} aria-label={`Choose ${named(id)}`} aria-describedby={describedBy}
          disabled={busy || off || (!chosen && choose.max !== 1 && choose.chosen.length >= choose.max)} onClick={() => toggle(id)}><Word word="Choose" /></button>
      </span>}
    </div>;
  };

  const ghost = drag?.moved ? { card: card(drag.id), at: drag.moved,
    place: place(rowOf(drag.id), placement[drag.row]!.indexOf(drag.id)),
    font: box.current?.querySelector<HTMLElement>(`[data-stage-card="${CSS.escape(drag.id)}"] [data-face]`)?.style.fontSize } : null;
  return <div ref={box} {...(rests ? { tabIndex: -1, 'data-rests': '' } : {})} className={styles.stage} data-single={single || undefined} data-stacked={stacked || undefined} data-grouped={grouped || undefined} data-list={list || undefined} aria-busy={busy || undefined}
    style={{ '--game-stage-n': slots } as CSSProperties}>
    <h2 className={styles.title} data-stage-words=""><b><PlayManaText text={title} /></b>{source && <span><PlayManaText text={source} /></span>}</h2>
    {detail && <p className={styles.detail} data-stage-words=""><PlayManaText text={detail} /></p>}
    {grouped ? <div className={styles.row} role="group" aria-label={title} data-grouped="" {...(whole ? { tabIndex: -1, onKeyDown: groupKey } : {})}>
      {listed.map(([row, ids], r) => <div key={row.id} className={styles.group} data-stage-group="" role="group" aria-label={`${row.label}, ${ids.length} card${ids.length === 1 ? '' : 's'}`}
        data-lower={r > 0 || undefined} data-whole={whole || undefined} data-chosen={choose?.chosen.includes(row.id) || undefined}
        onClick={whole ? (e) => { toggle(row.id); e.currentTarget.parentElement!.focus({ preventScroll: true }); } : undefined}>
        <span className={styles.groupTitle} data-stage-words="" aria-hidden="true">{row.label}<span>{ids.length}</span></span>
        <div className={styles.groupCards}>
          {ids.length ? ids.map((id, i) => item(id, row, i, r > 0)) : <span className={styles.empty}>Empty</span>}
        </div>
        {whole && <span className={styles.pick} data-stage-words="">
          <button type="button" aria-pressed={choose!.chosen.includes(row.id)} aria-label={`Choose ${row.label}`} aria-keyshortcuts={row.key.toUpperCase()} disabled={busy}><Word word="Choose" /></button>
        </span>}
      </div>)}
    </div> : <div className={styles.row} role="group" aria-label={title}>
      {choose ? choose.ids.map((id) => item(id, null, 0, false)) : line.map((id) => {
        const row = rowOf(id);
        return item(id, row, placement[row.id]!.indexOf(id), row !== rows[0]);
      })}
    </div>}
    <span className={styles.said} role="status" aria-live="polite">{said}</span>
    {ghost && drag && <span className={`${list ? styles.entry : styles.card} ${styles.ghost}`} aria-hidden="true" data-ghost={drag.id}
      style={{ left: drag.box.left + ghost.at.dx, top: drag.box.top + ghost.at.dy, inlineSize: drag.box.width, blockSize: drag.box.height, fontSize: list ? undefined : ghost.font } as CSSProperties}>
      {list ? <><span className={styles.place}>{ghost.place}</span><span className={styles.what}><StackRow card={ghost.card} count={copies(drag.id)} /></span></>
        : <PlayFaceView face={ghost.card.face} textOnly={textOnly(ghost.card)} />}
    </span>}
  </div>;
}

/** A button's word, in room for any of `words` (its own) in bold, so a pick
 * never moves the cards. */
function Word({ word, words = [word] }: { readonly word: string; readonly words?: readonly string[] }) {
  return <span className={styles.word}><span>{word}</span>{words.map((w) => <span key={w} data-word={w} aria-hidden="true" />)}</span>;
}

/** A card's pick of row as one button showing its row, opening a menu of
 * the rows, for stages with more rows than fit under a card. */
function RowMenu({ name, row, rows, words, busy, onPick }: {
  readonly name: string;
  /** Every row's word. */
  readonly words: readonly string[];
  readonly row: LibraryRow;
  readonly rows: readonly LibraryRow[];
  readonly busy?: boolean | undefined;
  readonly onPick: (to: LibraryRow) => void;
}) {
  const { trigger, menu } = useTableMenu();
  return <span className={styles.pick} data-stage-words="">
    <button type="button" className={styles.menu} {...trigger} disabled={busy} aria-label={`${name}: put on, ${row.short}`}>
      <Word word={row.short} words={words} /><TableBarIcon name="down" className={styles.chevron} />
    </button>
    <TableMenu label={`${name}: put on`} narrow align="start" {...menu}
      items={rows.map((to) => ({ kind: 'choice' as const, id: to.id, label: to.short, checked: to === row, onSelect: () => onPick(to) }))} />
  </span>;
}
