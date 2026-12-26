import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent, type RefObject } from 'react';
import { liveSelection, type PlayMenuItem, type PlayMenuTarget, type PlaySettings } from './play-adapter.ts';
import type { PlayTipAt } from './play-context.ts';
import { QUIET_FROM, useDragControl } from './play-drag.tsx';
import { markGroups, effectSources, type PlayEffect } from './play-effect-model.ts';
import { attachmentTree, decodeHandles } from './play-groups.ts';
import type { PlayCard, PlaySeat, PlayTableModel } from './play-model.ts';
import { preloadFaces } from './PlayCardFace.tsx';
import type { PreviewDock } from './PlayPreview.tsx';

const FOCUS_CARD = '[data-play-slot], [data-play-pile]';
const NO_EFFECTS: readonly PlayEffect[] = [];

const HOVER_DELAY_MS = 150;
const HOVER_LINGER_MS = 80;
/** Long enough to reach the preview's attachment chips from the card. */
const HOVER_REACH_MS = 450;

/** Whether a card lies behind the panel of chips beside the shown preview: the
 * pointer may only be crossing it to reach them. */
const behindChips = (table: HTMLElement | null, element: HTMLElement) => {
  const panel = table?.querySelector('[data-play-preview-lines][data-beside]:not([data-over]):has(> [data-play-chips])')?.getBoundingClientRect();
  const card = element.getBoundingClientRect();
  return Boolean(panel && card.left < panel.right && card.right > panel.left && card.top < panel.bottom && card.bottom > panel.top);
};

/** `asked`: shown by a click, not by pointing. `covered`: which of its covered cards is shown large. */
export interface Hovered { card: PlayCard; element: HTMLElement; reference?: boolean | undefined; asked?: boolean | undefined; covered?: number | undefined }
export interface MenuState {
  target: PlayMenuTarget; x: number; y: number; element: HTMLElement; beside?: { left: number; right: number } | undefined;
  /** A pile's menu instead of a card's. */
  pile?: string;
  longPress?: boolean;
}

/** Focus seat, drag/point state, menu/counter/preview state and selection sync. */
export function useTableControls({ model, view, actable, selected, onSelectionChange, onHoverChange, focus, onFocusChange }: {
  model: PlayTableModel;
  view: { readOnly: (seat: string) => boolean };
  actable: (id: string) => boolean;
  selected: ReadonlySet<string>;
  onSelectionChange: (ids: ReadonlySet<string>) => void;
  onHoverChange: ((id: string | null) => void) | undefined;
  focus: string | null | undefined;
  onFocusChange: ((seat: string | null) => void) | undefined;
}) {
  const [ownFocus, setOwnFocus] = useState<string | null>(null);
  const focusId = focus === undefined ? ownFocus : focus;
  const focusChange = useRef(onFocusChange);
  focusChange.current = onFocusChange;
  const controlled = focus !== undefined;
  const setFocus = useCallback((id: string | null) => {
    if (!controlled) setOwnFocus(id);
    focusChange.current?.(id);
  }, [controlled]);
  const [drag, setDrag] = useState<{ ids: readonly string[]; stack: readonly string[] | null } | null>(null);
  const dragging = drag?.ids ?? null, draggingStack = drag?.stack ?? null;
  const setDragging = useCallback((ids: readonly string[] | null, stack: readonly string[] | null = null) =>
    setDrag(ids ? { ids, stack } : null), []);
  const [over, setOver] = useState<string | null>(null);
  // The stack object pointed at or focused in the drawer: its arrows show.
  const [pointed, setPointed] = useState<string | null>(null);
  useEffect(() => { if (!dragging) setOver(null); }, [dragging]);
  const [menu, setMenu] = useState<MenuState | null>(null);
  /** The counter panel: the card it shows, the cards it steps and the card element it sits beside. */
  const [counters, setCounters] = useState<{ id: string; ids: readonly string[]; element: HTMLElement } | null>(null);
  const pendingCounters = useRef<PlayMenuTarget | null>(null);
  const [shown, setShown] = useState<Hovered | null>(null);
  const [dock, setDock] = useState<PreviewDock | null>(null);
  /** The rendered preview frame's height, for the card it shows. */
  const [frameHeight, setFrameHeight] = useState<{ id: string; height: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const showing = useRef(false);
  showing.current = shown !== null;
  const shownRef = useRef(shown);
  shownRef.current = shown;
  // Each seat, and whether the viewer may make its own edits.
  const access = useMemo(() => (model.opponents ?? []).map((seat) => ({ seat, readOnly: view.readOnly(seat.id) })), [model, view]);
  const cards = useMemo(() => indexCards(model, model.opponents ?? []), [model]);
  const hoverChange = useRef(onHoverChange);
  hoverChange.current = onHoverChange;
  // Only cards the viewer may act on join a selection, so a shared
  // selection never crosses the permission line; one that stops being
  // actable (its board or permission changed) leaves it at once.
  useEffect(() => {
    const kept = liveSelection(selected, actable);
    if (kept !== selected) onSelectionChange(new Set(kept));
  }, [selected, actable, onSelectionChange]);
  const select = useCallback((all: readonly string[], mode: 'replace' | 'toggle' | 'add') => {
    const ids = all.filter(actable);
    if (mode === 'replace') { onSelectionChange(new Set(ids)); return; }
    const next = new Set(selected);
    const allIn = ids.every((id) => next.has(id));
    for (const id of ids) {
      if (mode === 'toggle' && allIn) next.delete(id);
      else next.add(id);
    }
    onSelectionChange(next);
  }, [selected, onSelectionChange, actable]);
  return { focusId, setFocus, dragging, draggingStack, setDragging, over, setOver, pointed, setPointed, menu, setMenu, counters, setCounters, pendingCounters, shown, setShown, dock, setDock, frameHeight, setFrameHeight, timer, showing, shownRef, access, cards, hoverChange, select };
}

/** Hover preview timing, pointer-focus handoff, drag control and post-menu refocus. */
export function useTableHover({ root, model, cards, settings, setShown, timer, showing, shownRef, hoverChange, setDragging, setOver }: {
  root: RefObject<HTMLDivElement | null>;
  model: PlayTableModel;
  cards: ReadonlyMap<string, PlayCard>;
  settings: PlaySettings;
  setShown: (shown: Hovered | null) => void;
  timer: RefObject<ReturnType<typeof setTimeout> | null>;
  showing: RefObject<boolean>;
  shownRef: RefObject<Hovered | null>;
  hoverChange: RefObject<((id: string | null) => void) | undefined>;
  setDragging: (ids: readonly string[] | null, stack?: readonly string[] | null) => void;
  setOver: (id: string | null) => void;
}) {
  // The element the host's hotkey target came from, so a target that leaves
  // the table (or a grouped slot that changes handle) stops being one.
  const target = useRef<{ id: string; element: HTMLElement } | null>(null);
  // The seats a pointed-at or focused stack of attackers attacks, or that a card is
  // attached to, light at once.
  const [lit, setLit] = useState<readonly string[] | null>(null);
  const textCards = useRef(settings.textCards);
  textCards.current = settings.textCards;
  // Where the pointer lay still while something else came under it (a bar
  // closed, a card slid in), until it moves on; and the preview that waits for that.
  const still = useRef<{ x: number; y: number } | null>(null), waiting = useRef<(() => void) | null>(null);
  // One card looks active at a time: when the pointer moves to another card
  // or zone, focus leaves the card it rested on.
  const unfocus = useCallback((over: Node) => {
    const table = root.current, slot = table?.ownerDocument.activeElement?.closest(FOCUS_CARD);
    if (!table || !slot || !table.contains(slot) || !table.contains(over) || slot.contains(over)) return;
    table.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    const win = root.current?.ownerDocument.defaultView;
    if (!win) return;
    let at: { x: number; y: number } | null = null;
    const near = (e: PointerEvent, from: { x: number; y: number } | null, px: number) => !!from && e.pointerType !== 'touch' && Math.hypot(e.clientX - from.x, e.clientY - from.y) < px;
    const heard = (e: PointerEvent) => {
      const lay = still.current;
      if (!near(e, lay, QUIET_FROM)) still.current = null;
      // The browser says what a still pointer is over anew, at the place it last moved to.
      if (e.type !== 'pointermove') { if (near(e, at, 1)) still.current ??= at; return; }
      at = { x: e.clientX, y: e.clientY };
      if (still.current) return;
      const next = waiting.current;
      if (lay && e.pointerType === 'mouse') unfocus(e.target as Node);
      next?.();
    };
    const types = ['pointerout', 'pointerover', 'pointermove'] as const;
    for (const type of types) win.addEventListener(type, heard, true);
    return () => { for (const type of types) win.removeEventListener(type, heard, true); };
  }, []);
  const hover = useCallback((card: PlayCard | null, element: HTMLElement | null, reference?: boolean, covered?: number, seats?: readonly string[]) => {
    if (timer.current) clearTimeout(timer.current);
    waiting.current = null;
    const seat = card?.attack?.seat ?? card?.enchanting?.seat;
    setLit(seats?.length ? seats : seat === undefined ? null : [seat]);
    target.current = card && element ? { id: card.id, element } : null;
    hoverChange.current?.(card?.id ?? null);
    const close = () => {
      const reach = shownRef.current && (attachmentTree(shownRef.current.card).length > 0 || shownRef.current.card.covered?.length);
      timer.current = setTimeout(() => setShown(null), reach ? HOVER_REACH_MS : HOVER_LINGER_MS);
    };
    if (!card || !element) return close();
    // While the delay runs, so the preview usually opens on cached art.
    if (!textCards.current) preloadFaces(card);
    // A card that came under a still pointer shows once the pointer moves; one with focus, or in the shown one's place, at once.
    if (still.current && element !== shownRef.current?.element && !(element.closest('[data-play-slot]') ?? element).contains(element.ownerDocument.activeElement)) {
      waiting.current = () => hover(card, element, reference, covered, seats);
      return close();
    }
    const crossing = element !== shownRef.current?.element && behindChips(root.current, element);
    if (showing.current && !crossing) setShown({ card, element, reference, covered });
    else timer.current = setTimeout(() => setShown({ card, element, reference, covered }), crossing ? HOVER_REACH_MS : HOVER_DELAY_MS);
  }, []);
  useEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);
  // A click on a card that shows no menu of its own: its preview at once.
  const inspect = useCallback((card: PlayCard, element: HTMLElement, covered?: number) => {
    if (timer.current) clearTimeout(timer.current);
    waiting.current = null;
    target.current = { id: card.id, element };
    if (!textCards.current) preloadFaces(card);
    setShown({ card, element, asked: true, covered });
  }, []);
  // The pointer on the preview's covered cards or attachment chips keeps it open.
  const hold = useCallback((held: boolean) => {
    if (timer.current) clearTimeout(timer.current);
    if (!held) timer.current = setTimeout(() => setShown(null), HOVER_LINGER_MS);
  }, []);

  // A menu choice that moves its card: once the table updates, focus follows
  // the card, or rests on the table when the card left it.
  const { begin: beginDrag, register: registerDrop } = useDragControl(root, { setDragging, setOver, hover });
  const refocus = useRef<string | null>(null);
  useLayoutEffect(() => {
    const id = refocus.current, table = root.current;
    if (!id || !table) return;
    const card = Array.from(table.querySelectorAll<HTMLElement>('[data-play-card]')).find((el) => el.dataset.playId === id);
    const active = table.ownerDocument.activeElement;
    const lost = !active || active === table.ownerDocument.body;
    // Focus anywhere else means the player moved on.
    if (!lost && active !== card) { refocus.current = null; return; }
    if (card) { if (active !== card) card.focus({ preventScroll: true }); return; }
    refocus.current = null;
    table.focus({ preventScroll: true });
  }, [model]);

  useLayoutEffect(() => {
    const t = target.current;
    const holds = t && (t.element.dataset.previewId ?? t.element.dataset.playId ?? t.element.closest<HTMLElement>('[data-open] [data-stage-card]')?.dataset.stageCard);
    if (t && (!t.element.isConnected || holds !== t.id)) {
      target.current = waiting.current = null;
      if (timer.current) clearTimeout(timer.current);
      hoverChange.current?.(null);
      setLit(null);
      setShown(null);
    } else if (t && lit) {
      // A stack keeps its element as a token leaves it.
      const stack = decodeHandles(t.element.closest<HTMLElement>('[data-play-slot]')?.dataset.playIds).flatMap((id) => cards.get(id) ?? []);
      const seats = [...new Set(stack.flatMap((card) => card.attack?.seat ?? card.enchanting?.seat ?? []))];
      if (stack.length && seats.join() !== [...new Set(lit)].join()) setLit(seats.length ? seats : null);
    }
  });

  // What comes or goes under a still pointer leaves another card its focus and preview.
  const yields = useCallback((element: HTMLElement) => {
    const active = element.ownerDocument.activeElement, slot = active?.closest(FOCUS_CARD);
    // An attached card's slot lies inside its host's, and is another card.
    return !!still.current && target.current?.element !== element && !!slot && !!root.current?.contains(slot) && slot !== element.closest(FOCUS_CARD);
  }, []);
  const pointerOver = useCallback((e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.pointerType === 'mouse' && !still.current) unfocus(e.target as Node);
  }, []);

  return { lit, hover, inspect, hold, yields, beginDrag, registerDrop, refocus, pointerOver };
}

/** Effect highlighting, per-card/per-seat effect marks and mark tip positioning. */
export function useTableEffects({ root, model, settings, highlight }: {
  root: RefObject<HTMLDivElement | null>;
  model: PlayTableModel;
  settings: PlaySettings;
  highlight: PlayEffect | null | undefined;
}) {
  // What the host lights, or the cards a seat's mark points at, which dim
  // nothing else. The last beam shows: a name in the mark's list over the mark.
  const [beams, setBeams] = useState<readonly Pick<PlayEffect, 'cards' | 'seats' | 'source'>[]>([]);
  const light = useCallback((cards: readonly string[]) => {
    const mine = { cards, source: { name: '' } };
    setBeams((now) => [...now, mine]);
    return () => setBeams((now) => now.filter((beam) => beam !== mine));
  }, []);
  const lighting = beams.at(-1) ?? highlight;
  const effectLit = useMemo(() => {
    if (!lighting) return undefined;
    const roles = new Map<string, 'source' | 'target'>((lighting.cards ?? []).map((id) => [id, 'target']));
    for (const id of effectSources(lighting)) roles.set(id, 'source');
    return (id: string) => roles.get(id);
  }, [lighting]);
  // Effect marks, while the host shows them: per card and per seat. A
  // table-wide effect has no mark; the host's list shows it.
  const marked = settings.effectMarks ? model.effects ?? NO_EFFECTS : NO_EFFECTS;
  const marks = useMemo(() => {
    if (!marked.length) return undefined;
    const cards = new Map<string, PlayEffect[]>(), seats = new Map<string, PlayEffect[]>();
    const add = (map: Map<string, PlayEffect[]>, id: string, effect: PlayEffect) => map.set(id, [...map.get(id) ?? [], effect]);
    for (const effect of marked) {
      if (effect.table) continue;
      for (const id of effect.cards ?? []) add(cards, id, effect);
      for (const id of effect.seats ?? []) add(seats, id, effect);
    }
    return { card: (id: string) => cards.get(id) ?? NO_EFFECTS, seat: (id: string) => seats.get(id) ?? NO_EFFECTS };
  }, [marked]);
  // The tip keeps where it points, never the effects: they are found again
  // from the current marks on every render, and a mark that is gone (or an
  // element that left the page) drops the tip.
  const [tip, setTip] = useState<{ at: PlayTipAt; element: HTMLElement } | null>(null);
  const showTip = useCallback((at: PlayTipAt | null, element?: HTMLElement | null) =>
    setTip(at && element ? { at, element } : null), []);
  const tipEffects = useMemo(() => {
    if (!tip) return null;
    const { at } = tip;
    if (!marks) return null;
    const effects = 'seat' in at ? marks.seat(at.seat) : [...new Set(at.cards.flatMap(marks.card))];
    return markGroups(effects).find((group) => group.key === at.group)?.effects ?? null;
  }, [tip, marks]);
  // The tip sits above its mark (below, without room), inside the table.
  const tipRef = useRef<HTMLDivElement>(null);
  const [tipBox, setTipBox] = useState<CSSProperties | null>(null);
  useLayoutEffect(() => {
    const frame = root.current, own = tipRef.current;
    if (tip && (!tipEffects || !tip.element.isConnected)) { setTip(null); return; }
    if (!tip || !frame || !own) { setTipBox(null); return; }
    const at = tip.element.getBoundingClientRect(), box = frame.getBoundingClientRect(), size = own.getBoundingClientRect();
    const left = Math.max(8, Math.min(at.left + at.width / 2 - size.width / 2 - box.left, box.width - size.width - 8));
    const above = at.top - box.top - size.height - 6;
    setTipBox({ left, top: above >= 8 ? above : at.bottom - box.top + 6 });
  }, [tip, tipEffects]);
  return { light, lighting, effectLit, marks, tip, showTip, tipEffects, tipRef, tipBox };
}

/** Menu items that open a table panel get their action here. */
export function withPanels(items: readonly PlayMenuItem[], counters: (ids?: readonly string[]) => void): readonly PlayMenuItem[] {
  return items.map((item) => item.opens === 'counters' ? { ...item, onSelect: () => counters(item.ids), keepOpen: false }
    : item.items ? { ...item, items: withPanels(item.items, counters) } : item);
}

export function menuTitle(target: PlayMenuTarget, cards: ReadonlyMap<string, PlayCard>): string {
  const name = cards.get(target.id)?.face.name ?? target.name ?? 'Card';
  if (target.ids.length > 1) return `${target.ids.length} selected`;
  return target.group.length > 1 ? `${target.group.length} × ${name}` : name;
}

function indexCards(model: PlayTableModel, seats: readonly PlaySeat[]): Map<string, PlayCard> {
  const map = new Map<string, PlayCard>();
  const add = (card: PlayCard) => { map.set(card.id, card); card.attachments?.forEach(add); };
  for (const row of model.battlefield) for (const lane of row) lane.cards.forEach(add);
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  for (const zone of model.player.zones) zone.cards.forEach(add);
  for (const seat of seats) { seat.cards.forEach(add); seat.zones?.forEach((zone) => zone.cards.forEach(add)); seat.piles?.forEach((pile) => pile.top && add(pile.top)); }
  for (const pile of model.piles) if (pile.top) add(pile.top);
  return map;
}
