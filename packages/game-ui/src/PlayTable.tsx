import { Fragment, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode } from 'react';
import { PlayContext, usePlay, type PlayContextValue, type PlayTipAt } from './play-context.ts';
import { dragQuiet, SLIDE, useDragControl, useDrop } from './play-drag.tsx';
import { attachmentTree, bandSeats, boardSeats, candidateCount, candidateSplit, closedIds, decodeHandles, fitLane, groupCards, guardAdapter, tappedParts, liveSelection, markGroups, pileCandidates, playerAttachments, viewerModel, type PlayAdapter, type PlayCard, type PlayDrawer, type PlayEffect, type PlayFace, type PlayLane, type PlayMenuItem, type PlayMenuTarget, type PlayPile, type PlaySeat, type PlaySettings, type PlayStackSplit, type PlayTableModel, type PlayZone } from './play-model.ts';
import { PlayRollNotice, type PlayRollOutcome } from './PlayRollNotice.tsx';
import { PlayRevealNotice, type PlayReveal } from './PlayRevealNotice.tsx';
import { TableDice } from './TableThrow.tsx';
import { TableVoid } from './TableVoid.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { FaceDownMark, PlayCardView, PlayFaceView, preloadFaces } from './PlayCard.tsx';
import { seenFaceDown } from './play-badges.ts';
import { PlaySeatView, usePlainSeats } from './PlaySeat.tsx';
import { PlayHorizon } from './PlayHorizon.tsx';
import { PlayEffectTip } from './PlayEffects.tsx';
import { PlayStack, PlayStackArrows, PlayStackPeek, type PlayStackDot, type PlayStackOrder } from './PlayStack.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayMenu } from './PlayMenu.tsx';
import { PlayManaPoolView } from './PlayMana.tsx';
import mana from './PlayMana.module.css';
import { useOverlayDismiss } from './play-dismiss.ts';
import { PlayPreview, type PreviewDock } from './PlayPreview.tsx';
import { settledBox } from './bar-flow.ts';
import { placeOnStage, PREVIEW_GAIN, PREVIEW_STRIPS, PREVIEW_W, readStage } from './preview-place.ts';
import { fitCards, FIT, joinRows, RATIO } from './play-fit.ts';
import surface from './surface.module.css';
import styles from './PlayTable.module.css';

const NO_EFFECTS: readonly PlayEffect[] = [];

const HOVER_DELAY_MS = 150;
const HOVER_LINGER_MS = 80;
/** Long enough to reach the preview's attachment chips from the card. */
const HOVER_REACH_MS = 450;
/** Whether a card lies behind the panel of chips beside the shown preview: the
 * pointer may only be crossing it to reach them. */
const behindChips = (table: HTMLElement | null, element: HTMLElement) => {
  const panel = table?.querySelector('[data-play-preview-lines][data-beside]:not([data-over]):has(> [aria-label="Attached"])')?.getBoundingClientRect();
  const card = element.getBoundingClientRect();
  return Boolean(panel && card.left < panel.right && card.right > panel.left && card.top < panel.bottom && card.bottom > panel.top);
};

export interface PlayTableProps {
  model: PlayTableModel;
  adapter: PlayAdapter;
  settings: PlaySettings;
  selected: ReadonlySet<string>;
  onSelectionChange: (ids: ReadonlySet<string>) => void;
  /** The card under the pointer or focus, for host hotkeys. */
  onHoverChange?: ((id: string | null) => void) | undefined;
  /** Show other faces in the preview (the host tracks Shift). */
  alternate?: boolean;
  renderText?: ((face: PlayFace) => ReactNode) | undefined;
  label?: string;
  /** A short prompt: under the opening hand, or in play in its own row
   * between the battlefield and the hand, so it never covers a card. */
  prompt?: ReactNode;
  /** Objects the viewer is putting on the stack in an order they choose:
   * shown above the stack's top, first to resolve first. */
  stackOrder?: PlayStackOrder | null | undefined;
  /** A control in the stack section's header, such as "Resolve top". */
  stackAction?: ReactNode;
  /** The live table's pass dots in the stack header, in priority order. */
  stackDots?: readonly PlayStackDot[] | null | undefined;
  /** The current turn, any value that changes when it does: the dice tray
   * keys its roll to it. */
  turn?: unknown;
  /** A host panel over the table, such as a zone viewer. */
  overlay?: ReactNode;
  /** The pile the overlay belongs to: it opens beside that pile. */
  overlayAnchor?: string | null | undefined;
  /** `dock` lays the overlay along the board above the prompt and hand, as wide as
   * its content and at most `dockHeight` px tall; `popover` sits beside the
   * pile like `pile`. Neither dims the board. */
  overlayPlacement?: 'pile' | 'dock' | 'popover' | 'card' | undefined;
  /** Closes the overlay on a press outside it or Escape (see
   * `overlayDismisses`): a press on a pile is left to the pile, which
   * toggles or swaps it. Without it, the host closes the overlay itself. */
  onOverlayDismiss?: (() => void) | undefined;
  dockHeight?: number | undefined;
  drawer?: PlayDrawer | null | undefined;
  /** The seat whose board is shown at full size in place of the viewer's,
   * or null for the viewer's own. Uncontrolled when undefined. View state
   * only: the table never asks the host to keep it. */
  focus?: string | null | undefined;
  onFocusChange?: ((seat: string | null) => void) | undefined;
  /** An effect to light: its source and the cards it applies to stand out
   * and the rest of the table dims; a seat whose board is not shown lights
   * its chip when it holds one of them or the effect applies to its player. */
  highlight?: PlayEffect | null | undefined;
  rollNotice?: { outcome: PlayRollOutcome; early: boolean; onLand?: (id: number) => void; onDone: (id: number) => void } | null | undefined;
  /** Cards a player revealed, shown under their seat chip after any roll. */
  revealNotice?: { reveal: PlayReveal; onDone: (id: number) => void } | null | undefined;
  /** A right-click on empty table space (not a card, pile, seat or
   * control): the host opens its table menu at the pointer. */
  onTableMenu?: ((x: number, y: number) => void) | undefined;
  /** A decision's cards centred over the table (CenterStage), the rest of
   * the table blurred under them; the prompt row stays clear and still.
   * Closed, the table is clear and usable while the stage keeps its draft;
   * Esc toggles. Gone, it closes in reverse first. */
  stage?: PlayStage | null | undefined;
}

/** PlayTable's centred stage. */
export interface PlayStage {
  readonly content: ReactNode;
  readonly open: boolean;
  /** Esc: closes an open stage to show the table, or opens it again; a
   * browse, which only shows a pile, closes whole instead. */
  readonly onToggle: () => void;
  /** The stage's decision bar, for a host with no prompt row (the
   * playtester): it floats where the prompt row sits, the board unchanged. */
  readonly bar?: ReactNode;
  /** The pile it opened from (the Gallery): it grows out of that pile. */
  readonly origin?: string | null | undefined;
}

/** How long a stage that went stays: its exit, and its own bar's void closing. */
const STAGE_CLOSE_MS = 480;

/** `asked`: shown by a click, not by pointing. */
interface Hovered { card: PlayCard; element: HTMLElement; reference?: boolean | undefined; asked?: boolean | undefined }
interface MenuState {
  target: PlayMenuTarget; x: number; y: number; element: HTMLElement; beside?: { left: number; right: number } | undefined;
  /** A pile's menu instead of a card's. */
  pile?: string;
}

/** The interactive single-seat table: battlefield lanes, hand, piles, player
 * panel, hover preview, card menu and side drawer. The host supplies the
 * model and decides what every gesture means. */
export function PlayTable({ model: given, adapter: host, settings, selected, onSelectionChange, onHoverChange, alternate = false, renderText,
  label = 'Table', stackOrder, stackAction, stackDots, turn, prompt, overlay, overlayAnchor, overlayPlacement = 'pile', onOverlayDismiss, dockHeight = 320, drawer, focus, onFocusChange, highlight, rollNotice, revealNotice, onTableMenu, stage: given_stage = null }: PlayTableProps) {
  // The table as this viewer may see and use it: each card by its own seat.
  const view = useMemo(() => viewerModel(host, given), [host, given]);
  const model = view.model, actable = view.actable;
  const adapter = useMemo(() => guardAdapter(host, actable), [host, actable]);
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

  // The element the host's hotkey target came from, so a target that leaves
  // the table (or a grouped slot that changes handle) stops being one.
  const target = useRef<{ id: string; element: HTMLElement } | null>(null);
  // The seat a pointed-at or focused attacker attacks, or that a card is
  // attached to, lights at once.
  const [lit, setLit] = useState<string | null>(null);
  const textCards = useRef(settings.textCards);
  textCards.current = settings.textCards;
  const hover = useCallback((card: PlayCard | null, element: HTMLElement | null, reference?: boolean) => {
    if (timer.current) clearTimeout(timer.current);
    setLit(card?.attack?.seat ?? card?.enchanting?.seat ?? null);
    target.current = card && element ? { id: card.id, element } : null;
    hoverChange.current?.(card?.id ?? null);
    if (!card || !element) {
      const reach = shownRef.current && attachmentTree(shownRef.current.card).length > 0;
      timer.current = setTimeout(() => setShown(null), reach ? HOVER_REACH_MS : HOVER_LINGER_MS);
      return;
    }
    // While the delay runs, so the preview usually opens on cached art.
    if (!textCards.current) preloadFaces(card);
    const crossing = element !== shownRef.current?.element && behindChips(root.current, element);
    if (showing.current && !crossing) setShown({ card, element, reference });
    else timer.current = setTimeout(() => setShown({ card, element, reference }), crossing ? HOVER_REACH_MS : HOVER_DELAY_MS);
  }, []);
  useEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);
  // A click on a card that shows no menu of its own: its preview at once.
  const inspect = useCallback((card: PlayCard, element: HTMLElement) => {
    if (timer.current) clearTimeout(timer.current);
    target.current = { id: card.id, element };
    if (!textCards.current) preloadFaces(card);
    setShown({ card, element, asked: true });
  }, []);
  // The pointer on the preview's attachment chips keeps it open.
  const hold = useCallback((held: boolean) => {
    if (timer.current) clearTimeout(timer.current);
    if (!held) timer.current = setTimeout(() => setShown(null), HOVER_LINGER_MS);
  }, []);

  // A menu choice that moves its card: once the table updates, focus follows
  // the card, or rests on the table when the card left it.
  const root = useRef<HTMLDivElement>(null);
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
    const holds = t && (t.element.dataset.playId ?? t.element.closest<HTMLElement>('[data-open] [data-stage-card]')?.dataset.stageCard);
    if (t && (!t.element.isConnected || holds !== t.id)) {
      target.current = null;
      hoverChange.current?.(null);
      setShown(null);
    }
  }, [model]);

  // One card looks active at a time: when the pointer moves to another card
  // or zone, focus leaves the card it rested on.
  const pointerOver = useCallback((e: PointerEvent<HTMLDivElement>) => {
    if (e.pointerType !== 'mouse') return;
    const active = e.currentTarget.ownerDocument.activeElement;
    const slot = active instanceof HTMLElement ? active.closest('[data-play-slot]') : null;
    if (!slot || !e.currentTarget.contains(slot) || slot.contains(e.target as Node)) return;
    e.currentTarget.focus({ preventScroll: true });
  }, []);

  // A card's menu opens beside the card, so it never hides the card's counters.
  // A host with nothing to offer (such as the live client's own card with
  // no legal action) opens no menu at all, never a heading alone.
  const openMenu = useCallback((target: PlayMenuTarget, x: number, y: number, element: HTMLElement) => {
    if (!actable(target.id) || !target.ids.every(actable) || !adapter.menu(target).length) return;
    if (!element.hasAttribute('data-play-card')) { setMenu({ target, x, y, element }); return; }
    const box = element.getBoundingClientRect();
    setMenu({ target, x: box.right + 6, y: Math.max(box.top, Math.min(y, box.bottom - 24)), element, beside: { left: box.left - 6, right: box.right + 6 } });
  }, [actable, adapter]);
  const openPileMenu = useCallback((id: string, x: number, y: number, element: HTMLElement) => {
    if (!adapter.pileMenu?.(id).length) return;
    setMenu({ target: { id, ids: [], group: [], zone: id }, x, y, element, pile: id });
  }, [adapter]);
  // The panel sits beside the card it edits, whichever control opened it.
  const openCounters = useCallback((id: string, element: HTMLElement, all: readonly string[] = [id]) => {
    const ids = all.filter(actable);
    if (!actable(id) || !ids.length) return;
    const card = element.hasAttribute('data-play-card') ? element
      : element.closest('[data-play-slot]')?.querySelector<HTMLElement>(':scope > [data-play-card]') ?? element;
    setCounters({ id, ids, element: card });
  }, [actable]);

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
    if (lighting.source.id) roles.set(lighting.source.id, 'source');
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
  const stackZone = model.stack?.id ?? null;
  const context = useMemo<PlayContextValue>(() => ({
    adapter, settings, selected, select, hover, inspect, openMenu, openPileMenu, stackZone, dragging, draggingStack, beginDrag, registerDrop, over, openCounters,
    counting: counters?.id ?? null, renderText, actable, lit: effectLit, light, marks, tip: showTip,
  }), [adapter, settings, selected, select, hover, inspect, openMenu, openPileMenu, stackZone, dragging, draggingStack, beginDrag, registerDrop, over, openCounters, counters, renderText, actable, effectLit, light, marks, showTip]);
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

  // Size cards from the measured layout box and what is on the table.
  const layout = useRef<HTMLDivElement>(null);
  const overlayRef = useRef<HTMLDivElement>(null);
  useOverlayDismiss(overlayRef, Boolean(overlay), onOverlayDismiss);
  const [box, setBox] = useState<{ width: number; height: number } | null>(null);
  // The table's own width, which the drawer beside the board never changes:
  // the hand is sized for it.
  const [tableWidth, setTableWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const element = layout.current, table = root.current;
    if (!element || !table) return;
    const measure = () => {
      const width = element.clientWidth, height = element.clientHeight;
      setBox((prev) => prev && prev.width === width && prev.height === height ? prev : { width, height });
      setTableWidth(table.clientWidth);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    observer.observe(table);
    return () => observer.disconnect();
  }, []);
  const opening = model.handReveal === 'full';
  // In play the prompt takes a row of its own; the cards are fitted to what
  // it leaves, as measured, so none sits under it.
  const prompted = Boolean(prompt) && !opening;
  const promptRef = useRef<HTMLDivElement>(null);
  const band = useRef<HTMLDivElement>(null);
  const [promptHeight, setPromptHeight] = useState(0);
  useLayoutEffect(() => {
    const element = promptRef.current;
    if (!prompted || !element) { setPromptHeight(0); return; }
    const measure = () => setPromptHeight(Math.ceil(element.getBoundingClientRect().height));
    measure();
    const observer = new ResizeObserver(measure);
    // Its border box: a tray's room is padding.
    observer.observe(element, { box: 'border-box' });
    return () => observer.disconnect();
  }, [prompted]);
  // The row eases to a bar's new height (a second row, a tray), so the board
  // above slides and resizes to fit rather than snapping.
  const promptRow = useEase(prompted ? promptHeight : 0);
  // A reveal over the board's cards: the board makes room under it, easing in and out.
  const revealShown = revealNotice && !rollNotice && !overlay && !opening ? revealNotice.reveal.id : null;
  const [revealRoom, setRevealRoom] = useState<{ id: number; px: number } | null>(null);
  const onRevealRoom = useCallback((id: number, px: number) => setRevealRoom((was) => was?.id === id && was.px === px ? was : { id, px }), []);
  // Never more than the board can give at its smallest cards (fit.spare, past
  // the room it already gives), so no card goes under the prompt.
  const [noticeRoom, setNoticeRoom] = useState(0);
  const noticeRow = useEase(noticeRoom, true);
  // Every player has a chip in the band, the viewer's among them, in an order
  // that never changes: showing another seat's board only marks its chip.
  const shownSeat = opening ? undefined : access.find(({ seat }) => seat.id === focusId && seat.battlefield && !seat.out);
  const seats = useMemo(() => bandSeats(model, shownSeat?.seat.id, opening).map((entry) => ({ ...entry, readOnly: view.readOnly(entry.seat.id) })),
    [model, shownSeat, opening, view]);
  // The chips an effect lights: its players', and each board or pile not
  // shown that holds its source or a card it applies to.
  const litSeats = useMemo(() => {
    if (!lighting) return null;
    const boards = boardSeats(model), showing = shownSeat?.seat.id ?? model.player.id ?? 'player';
    const seats = new Set(lighting.seats ?? []);
    const ids = [...(lighting.cards ?? []), ...(lighting.source.id ? [lighting.source.id] : [])];
    for (const id of ids) {
      const board = boards.get(id);
      if (board !== undefined && board !== showing) seats.add(board);
    }
    // So do a seat's closed piles and command zone holding one of them.
    for (const seat of [{ id: model.player.id ?? 'player', piles: model.piles, zones: model.player.zones }, ...model.opponents ?? []]) {
      if (seat.id === showing) continue;
      const held = closedIds(seat);
      if (ids.some((id) => held.includes(id))) seats.add(seat.id);
    }
    return seats;
  }, [lighting, model, shownSeat]);
  // The cards attached to players, less what is phased out (CR 702.26b).
  const attached = useMemo(() => playerAttachments(model).filter(({ card }) => !card.phasedOut), [model]);
  // So do the players selected cards are attached to.
  const selectedSeats = useMemo(() => new Set([...selected].flatMap((id) => cards.get(id)?.enchanting?.seat ?? [])), [selected, cards]);
  const rollBoard = shownSeat?.seat.id ?? model.player.id ?? 'player';
  const sourceCard = rollNotice?.outcome.source?.card;
  const sourceBoard = useMemo(() => sourceCard ? boardSeats(model).get(sourceCard) : undefined, [model, sourceCard]);
  const rollSeat = sourceBoard ?? rollNotice?.outcome.seat;
  const rollAnchor = sourceCard && !opening && (sourceBoard === rollBoard || model.stack?.cards.some((card) => card.id === sourceCard))
    ? sourceCard : null;
  const [landedDiceId, setLandedDiceId] = useState<number | null>(null);
  const [rollAnnouncement, setRollAnnouncement] = useState<{ id: number | string; message: string } | null>(null);
  const announceRoll = useCallback((id: number | string, message: string) => {
    setRollAnnouncement((previous) => previous?.id === id ? previous : { id, message });
  }, []);
  // The stack peeks from the band's first row at every width, so nothing on
  // the board moves as objects come and go; its list opens only when asked.
  const peeking = Boolean(model.stack) && seats.length > 0;
  const [listOpen, setListOpen] = useState(false);
  const fit = useMemo(() => {
    if (!box) return null;
    const split = candidateSplit(adapter);
    const rows = (shownSeat?.seat.battlefield ?? model.battlefield).map((row) => row.map((lane) => fitLane(lane.cards, split)));
    return fitCards({ ...box, rows, hand: model.hand.cards.length, opening, seats: seats.map(({ seat }) => ({ out: Boolean(seat.out) })),
      prompt: promptRow + noticeRow, rowSetting: settings.rows ?? 'auto', peek: peeking, ...tableWidth ? { handWidth: tableWidth } : {} });
  }, [box, model, adapter, opening, seats, shownSeat, promptRow, noticeRow, settings.rows, peeking, tableWidth]);
  const roomWanted = revealRoom && revealRoom.id === revealShown ? revealRoom.px : 0;
  const roomCap = fit ? fit.spare + noticeRow : 0;
  useLayoutEffect(() => setNoticeRoom(Math.min(roomWanted, Math.floor(roomCap))), [roomWanted, roomCap]);
  const plain = usePlainSeats(band, seats.map(({ seat }, i) => {
    const offer = adapter.candidate?.(seat.id);
    return [seat.id, offer?.short ?? offer?.label ?? '', fit?.seatWidths[i], fit?.seatCells, shownSeat?.seat.id === seat.id || !offer ? 0 : candidateCount(seat.cards, adapter) + pileCandidates(seat.piles, adapter)].join(':');
  }).join());
  const sizing = {
    ...fit ? { '--game-card-w': `${fit.card}px`, '--game-hand-w': `${fit.hand}px`, '--game-hand-step': `${fit.handStep}px` } : {},
    ...promptRow ? { '--game-prompt-row': `${promptRow}px` } : {},
    ...noticeRow ? { '--game-notice-room': `${noticeRow}px` } : {},
  } as CSSProperties;

  const [stageBox, setStageBox] = useState<CSSProperties | null>(null);
  // The preview has one home, the field's top right beside the rail, at one
  // size for every card; it moves to the mirrored top left only while the
  // card would sit under it. It follows the live card and goes when the card
  // leaves its element.
  useLayoutEffect(() => {
    const table = root.current, frame = layout.current;
    if (!shown || !table || !frame) { setDock(null); return; }
    if (!shown.element.isConnected) { setShown(null); return; }
    const outer = table.getBoundingClientRect(), inner = frame.getBoundingClientRect();
    const rail = frame.querySelector('[data-play-rail]')?.getBoundingClientRect();
    // The field, or the board beside the rail while choosing an opening hand.
    const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect();
    const start = field?.left ?? inner.left + FIT.pad, end = field?.right ?? (rail?.left ?? inner.right) - FIT.pad;
    const top = field?.top ?? inner.top + FIT.pad, bottom = field?.bottom ?? inner.bottom - FIT.inset;
    // Where the card rests: less any slide its slot is still making (useSlide).
    // A hand card turns and rises inside its slot, which never does: measure the slot.
    const slot = shown.element.closest<HTMLElement>('[data-play-slot]');
    const slide = slot && slot.getAnimations?.().length ? new DOMMatrixReadOnly(getComputedStyle(slot).transform).m41 : 0;
    const rect = (slot?.dataset.size === 'hand' ? slot : shown.element).getBoundingClientRect();
    const card = { left: rect.left - slide, right: rect.right - slide, top: rect.top, bottom: rect.bottom, width: rect.width };
    const live = cards.get(shown.card.id) ?? shown.card;
    // A text face whose rules the card cuts short (PlayCard .textRules) gets a
    // preview that shows them whole, at least PREVIEW_GAIN wider than the card.
    const rules = shown.element.querySelector<HTMLElement>('[data-play-rules]');
    const art = rules?.closest('[data-art]')?.getAttribute('data-art');
    const cut = Boolean(rules && (!art || art === 'text' || art === 'failed') && rules.scrollHeight > rules.clientHeight + 1);
    // Full width unless the field is too short for the image and every strip under it.
    const fitted = Math.min(PREVIEW_W, (bottom - top - PREVIEW_STRIPS) / RATIO, end - start);
    const width = Math.max(0, cut ? Math.max(fitted, Math.min(PREVIEW_W, card.width * PREVIEW_GAIN, end - start)) : fitted);
    // A card already shown about as large as its preview would be (often
    // the opening hand, a large look) gets none, judged by the measured
    // sizes, unless the preview adds something: counters, marks, facts,
    // ongoing effects, attachments, a face-down card's face the viewer may see or, with
    // Shift, its other face. A reference, or a stack banner, row or order row
    // (its art or a thumb, never the card), shows no card, so always gets one.
    const adds = Boolean(shown.reference || slot?.dataset.size === 'banner' || slot?.dataset.size === 'row' || shown.element.closest('[data-order-id]') || cut || live.counters?.length || live.marks?.length || live.facts?.length
      || model.effects?.some((effect) => effect.cards?.includes(live.id)) || attachmentTree(live).length
      || (live.faceDown && live.hiddenFace) || (alternate && live.otherFace));
    const within = (box: { left: number; right: number; top: number; bottom: number }) => ({ left: box.left - outer.left, right: box.right - outer.left, top: box.top - outer.top, bottom: box.bottom - outer.top });
    const bounds = within({ left: inner.left + FIT.pad, right: inner.right - FIT.pad, top: Math.max(outer.top, 0), bottom: Math.min(outer.bottom, table.ownerDocument.documentElement.clientHeight) });
    const settle = (next: PreviewDock | null) => setDock((prev) => JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
    // A card on an open stage previews anywhere on the veiled table, clear of
    // the choices; never smaller than worth showing, so some get none, but a
    // click always asks for one.
    const onStage = stageRef.current;
    if (onStage?.contains(shown.element)) {
      // A stage put away (View table, its end) takes its preview along.
      if (!onStage.hasAttribute('data-open')) { setShown(null); return; }
      const read = readStage(table, onStage, shown.element, { ...bounds, top: Math.max(bounds.top, inner.top - outer.top + FIT.pad), bottom: bounds.bottom - FIT.pad });
      // A row shows its card's art alone, so its height says how large.
      const least = Math.min(read.card.right - read.card.left, (read.card.bottom - read.card.top) / RATIO) * PREVIEW_GAIN;
      const place = least > PREVIEW_W && !adds && !shown.asked ? null : placeOnStage(read.stage, read.card, Math.min(PREVIEW_W, least), frameHeight?.id === live.id ? frameHeight.height : undefined);
      settle(place && { left: place.left, top: place.top, width: place.width, floor: read.floor, bounds, card: read.card, stage: { ...read.stage, over: place.over } });
      return;
    }
    if (width < card.width * PREVIEW_GAIN && !adds) { setDock(null); return; }
    // Collisions use the rendered preview's height once it has one (measured
    // before paint), else the reserve.
    const height = frameHeight?.id === live.id ? frameHeight.height : width * RATIO + PREVIEW_STRIPS;
    const overlap = (x: number) => Math.max(0, Math.min(card.right, x + width) - Math.max(card.left, x))
      * Math.max(0, Math.min(card.bottom, top + height) - Math.max(card.top, top));
    const home = end - width;
    let x = overlap(home) > overlap(start) ? start : home;
    // A face grown past the room left above the bar lies over the bar while it shows.
    settle({ left: x - outer.left, top: top - outer.top, width, ...(top + height > bottom ? { above: true } : {}), floor: bottom - outer.top, card: within(card), bounds });
  }, [shown, model, box, cards, alternate, frameHeight, stageBox, given_stage]);

  // A viewer opens beside its pile, growing to the left and up from its
  // bottom, or down from its top where that leaves more room.
  const [overlayBox, setOverlayBox] = useState<CSSProperties | null>(null);
  // A card overlay placed under its source: its content turns to face it.
  const [overlayBelow, setOverlayBelow] = useState(false);
  useLayoutEffect(() => {
    const frame = layout.current;
    setOverlayBelow(false);
    if (!overlay || !frame) { setOverlayBox(null); return; }
    const outer = frame.getBoundingClientRect(), gap = FIT.pad;
    if (overlayPlacement === 'card' && overlayAnchor) {
      const slot = Array.from(frame.querySelectorAll<HTMLElement>('[data-play-ids]'))
        .find((el) => decodeHandles(el.dataset.playIds).includes(overlayAnchor));
      const face = slot?.querySelector(':scope > [data-play-card]');
      const card = face?.getBoundingClientRect();
      const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect() ?? outer;
      const floor = promptRef.current?.getBoundingClientRect().top ?? field.bottom;
      const width = overlayRef.current!.offsetWidth, height = overlayRef.current!.offsetHeight;
      // Place the chooser on clear felt above its source, else below it,
      // sliding it along the source past other cards before using its face.
      const middle = card ? card.left + card.width / 2 : field.left + field.width / 2;
      const cards = Array.from(frame.querySelectorAll('[data-play-field] [data-play-card]'))
        .filter(el => el !== face).map(el => el.getBoundingClientRect());
      const clear = (top: number) => {
        if (top < field.top || top + height > floor) return undefined;
        const obstacles = cards.filter(rect => rect.top < top + height && rect.bottom > top);
        return [middle - width / 2, ...obstacles.flatMap(rect => [rect.left - width - 4, rect.right + 4])]
          .map(x => Math.max(field.left, Math.min(x, field.right - width)))
          .filter(x => x <= middle && x + width >= middle)
          .sort((a, b) => Math.abs(a + width / 2 - middle) - Math.abs(b + width / 2 - middle))
          .find(x => !obstacles.some(rect => rect.left < x + width && rect.right > x));
      };
      // With no clear felt, covering a neighbour beats covering the source.
      const above = Math.min(card?.top ?? floor, floor) - gap - height;
      const sides = [above, ...(card ? [card.bottom + gap] : [])];
      const fits = (y: number) => y >= field.top && y + height <= floor;
      const stacked = sides.find(y => clear(y) !== undefined) ?? (card ? sides.find(fits) : undefined);
      // Too tall for above or below: beside the source, right then left,
      // clear felt first, before its face.
      const besideTop = card ? Math.max(field.top, Math.min(card.top + card.height / 2 - height / 2, floor - height)) : 0;
      const covers = (x: number) => Number(cards.some(r => r.left < x + width && r.right > x && r.top < besideTop + height && r.bottom > besideTop));
      const beside = card && stacked === undefined && fits(besideTop)
        ? [card.right + gap, card.left - gap - width].filter(x => x >= field.left && x + width <= field.right).sort((a, b) => covers(a) - covers(b))[0]
        : undefined;
      const top = beside !== undefined ? besideTop : stacked;
      const left = top === undefined ? undefined
        : beside ?? clear(top) ?? Math.max(field.left, Math.min(middle - width / 2, field.right - width));
      const position = card && top === undefined ? {
        left: card.left - outer.left, top: card.top - outer.top,
        width: card.width, maxHeight: card.height,
      } : {
        left: (left ?? field.left) - outer.left, top: Math.max(field.top, top ?? above) - outer.top,
        maxWidth: field.width, maxHeight: floor - field.top - gap,
      };
      setOverlayBox(prev => JSON.stringify(prev) === JSON.stringify(position) ? prev : position);
      // Below, read from where the box lands against the source, not from its row.
      setOverlayBelow(!!card && 'top' in position && Number(position.top) + outer.top >= card.bottom);
      return;
    }
    const rail = frame.querySelector('[data-play-rail]')?.getBoundingClientRect();
    const pile = overlayAnchor ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-pile]'))
      .find((el) => el.dataset.playPile === overlayAnchor)?.getBoundingClientRect() : undefined;
    // A popover for a seat opens under the seat's header.
    const seat = overlayAnchor && !pile ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-seat]'))
      .find((el) => el.dataset.playSeat === overlayAnchor)?.getBoundingClientRect() : undefined;
    if (seat && overlayPlacement === 'popover') {
      // It keeps inside the table: at its own width, and no lower than the bottom.
      const width = overlayRef.current?.offsetWidth || 320;
      const top = Math.min(seat.top - outer.top + FIT.seatStrip, outer.height - gap);
      const below: CSSProperties = {
        insetInlineStart: Math.max(gap, Math.min(seat.left - outer.left, outer.width - width - gap)),
        insetBlockStart: top,
        maxInlineSize: outer.width - gap * 2,
        maxBlockSize: Math.max(0, outer.height - top - gap),
      };
      setOverlayBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(below) ? prev : below);
      return;
    }
    const right = rail ? outer.right - rail.left + gap : gap;
    // It stays on the board, above the hand.
    const hand = frame.querySelector('[data-play-hand]')?.getBoundingClientRect();
    const handTop = hand ? outer.bottom - hand.top + FIT.rowGap : FIT.inset;
    const bottom = Math.max(pile ? outer.bottom - pile.bottom : FIT.inset, handTop);
    if (overlayPlacement === 'dock') {
      // Above the prompt row too, so a docked panel never covers the bar.
      const prompt = promptRef.current?.getBoundingClientRect();
      const floor = prompt?.height ? outer.bottom - prompt.top + FIT.rowGap : handTop;
      const docked: CSSProperties = {
        insetInlineStart: FIT.pad, insetInlineEnd: right, insetBlockEnd: floor,
        blockSize: Math.max(0, Math.min(dockHeight, outer.height - floor - gap)),
      };
      setOverlayBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(docked) ? prev : docked);
      return;
    }
    const maxInlineSize = Math.max(0, outer.width - right - gap);
    // A pile high on the rail has more room below its top than above its
    // bottom: there the viewer hangs down from the pile's top instead.
    const up = outer.height - bottom - gap;
    const down = pile ? outer.bottom - handTop - pile.top : 0;
    const next: CSSProperties = pile && down > up
      ? { insetInlineEnd: right, insetBlockStart: pile.top - outer.top, maxInlineSize, maxBlockSize: Math.max(0, down) }
      : { insetInlineEnd: right, insetBlockEnd: bottom, maxInlineSize, maxBlockSize: Math.max(0, up) };
    setOverlayBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
  }, [overlay, overlayAnchor, overlayPlacement, dockHeight, box, model]);

  // The stage as shown: one that went stays, closing and inert, while its
  // exit runs; then it unmounts. Its floating bar goes at once, so the
  // void closes behind it.
  const lastStage = useRef<PlayStage | null>(null);
  if (given_stage) lastStage.current = given_stage;
  const [, setStageGone] = useState(0);
  useEffect(() => {
    if (given_stage || !lastStage.current) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const timer = setTimeout(() => { lastStage.current = null; setStageGone((n) => n + 1); }, still ? 0 : STAGE_CLOSE_MS);
    return () => clearTimeout(timer);
  }, [given_stage]);
  const stage = given_stage ?? (lastStage.current && { ...lastStage.current, open: false, bar: null });
  const staged = Boolean(stage);
  const origin = stage?.origin ?? null;
  const stageBarRef = useRef<HTMLDivElement>(null);
  // Esc toggles the stage, wherever focus is, once everything nearer took
  // its turn (bubbling to the window): a field, an open menu, dialog or
  // viewer, the stack list, or the stage's own drag.
  const toggleStage = useRef<(() => void) | null>(null);
  toggleStage.current = given_stage?.onToggle ?? null;
  useEffect(() => {
    const doc = root.current?.ownerDocument;
    if (!staged || !doc) return;
    const esc = (e: KeyboardEvent) => {
      const target = e.target as Element | null;
      if (e.key !== 'Escape' || e.defaultPrevented || !toggleStage.current || listedRef.current
        || target?.closest?.('input, textarea, select, [role="menu"], [role="dialog"], dialog')
        || doc.querySelector('dialog[open], [popover]:popover-open, [data-play-overlay]')) return;
      e.preventDefault();
      e.stopPropagation();
      toggleStage.current();
    };
    doc.defaultView?.addEventListener('keydown', esc);
    return () => doc.defaultView?.removeEventListener('keydown', esc);
  }, [staged]);
  // Open, the stage alone takes focus: the table under the veil is inert.
  const stageOpenNow = Boolean(stage?.open);
  useEffect(() => {
    const el = layout.current;
    if (!el) return;
    for (const child of el.children) {
      if (child.matches(`.${styles.prompt}, .${styles.stage}, .${styles.veil}`)) continue;
      if (stageOpenNow && !child.hasAttribute('inert')) { child.setAttribute('inert', ''); child.setAttribute('data-stage-inert', ''); }
      else if (!stageOpenNow && child.hasAttribute('data-stage-inert')) { child.removeAttribute('inert'); child.removeAttribute('data-stage-inert'); }
    }
  });
  // Back from the table, or asked for again as it closes, focus returns to
  // the stage's first card, or to the Gallery.
  const stageRef = useRef<HTMLDivElement>(null);
  const stageOpen = stage?.open;
  const wasOpen = useRef(stageOpen);
  useEffect(() => {
    if (stageOpen && wasOpen.current === false)
      (stageRef.current?.querySelector<HTMLElement>('[data-face]') ?? stageRef.current?.querySelector<HTMLElement>('[tabindex="-1"]'))?.focus({ preventScroll: true });
    wasOpen.current = stageOpen;
  }, [stageOpen]);

  const live = shown ? cards.get(shown.card.id) ?? shown.card : null;
  const menuLabel = menu?.pile ? [...model.piles, ...(shownSeat?.seat.piles ?? [])].find((pile) => pile.id === menu.pile)?.label ?? menu.pile
    : menu ? menuTitle(menu.target, cards) : '';
  const menuItems = menu ? (menu.pile ? adapter.pileMenu?.(menu.pile) ?? [] : adapter.menu(menu.target)) : [];
  // A menu whose items all went (the table moved on) closes.
  const menuGone = menu !== null && menuItems.length === 0;
  useEffect(() => { if (menuGone) setMenu(null); }, [menuGone]);
  const board = shownSeat?.seat;
  const zones = board?.zones ?? model.player.zones;
  const piles = board?.piles ?? model.piles;
  const railRef = useRef<HTMLElement>(null);
  useRailNames(railRef, zones.map((zone) => zone.cards.map((card) => `${card.id}:${card.face.name}`).join(',')).join('|'));
  const matTone = useRef(1);
  if (board) matTone.current = board.tone ?? 1;
  const [front = [], ...rest] = board?.battlefield ?? model.battlefield;
  const stack = model.stack;
  // The stack shows in the drawer only while its list is open, and only the
  // peek opens it: a decision about the stack (triggers to order, a stack
  // target) shows on the stage, so nothing on the board moves by itself.
  const busy = Boolean(!opening && stack && (stack.cards.length > 0 || (stackOrder?.cards.length ?? 0) > 0));
  const listed = stack && peeking && listOpen && busy ? stack : null;
  const listedRef = useRef(listed);
  listedRef.current = listed;
  // The open list closes as the stack empties, so a later spell never
  // reopens it over a choice.
  if (listOpen && (!busy || !peeking)) setListOpen(false);
  const peekButton = useRef<HTMLButtonElement>(null);
  const asideRef = useRef<HTMLElement>(null);
  const listId = useId();
  const closeList = useCallback(() => {
    if (asideRef.current?.ownerDocument.activeElement?.closest('[data-play-stack]')) peekButton.current?.focus({ preventScroll: true });
    setListOpen(false);
  }, []);
  // A list that went with the stack (its last object resolved) leaves focus
  // on the peek, or on the table once the peek rests disabled.
  const wasListed = useRef(false);
  useLayoutEffect(() => {
    const doc = root.current?.ownerDocument;
    if (!listed && wasListed.current && doc && (!doc.activeElement || doc.activeElement === doc.body)) {
      const peek = peekButton.current;
      (peek && !peek.disabled ? peek : root.current)?.focus({ preventScroll: true });
    }
    wasListed.current = Boolean(listed);
  }, [listed]);
  // Only the peek or Esc closes the list: like any drawer it narrows the
  // board, so closing it on an outside press would move the board under it.
  useOverlayDismiss(asideRef, Boolean(listed), closeList, true);
  // Opened from the keyboard, focus moves to the list's first object.
  const focusList = useRef(false);
  useLayoutEffect(() => {
    if (!listed) return;
    if (focusList.current) asideRef.current?.querySelector<HTMLElement>('[data-play-card]')?.focus({ preventScroll: true });
    focusList.current = false;
  }, [listed]);
  const peek = peeking && stack ? <PlayStackPeek key="peek" zone={stack} order={stackOrder} busy={busy} open={Boolean(listed)} list={listId} button={peekButton}
    onToggle={(keyboard) => { focusList.current = keyboard && !listed; setListOpen(!listed); }} /> : null;
  // The peek closes the band's first row: one keyed list with the seats, so
  // a row that reflows moves it without remounting it.
  const firstBreak = fit?.seatBreaks.indexOf(true) ?? -1;
  const opened = drawer?.open ? drawer : null;
  const aside = Boolean(opened || listed);
  // The stage spans the board over the battlefield, down to the bar, and
  // follows the bar's height; a bar that replaces another is watched anew.
  // While it closes, its bar already gone, it keeps the box it had.
  const leaving = staged && !given_stage;
  const barOf = () => (stageBarRef.current ?? promptRef.current)?.querySelector<HTMLElement>('section') ?? null;
  const [stageFoot, setStageFoot] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => { if (!leaving) setStageFoot(staged ? barOf() : null); });
  useLayoutEffect(() => {
    const frame = layout.current;
    if (leaving) return;
    if (!staged || !frame) { setStageBox(null); return; }
    const measure = () => {
      const outer = frame.getBoundingClientRect();
      const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect();
      const bar = barOf();
      if (!field) return;
      const floor = bar?.offsetHeight ? settledBox(bar).top - FIT.rowGap : field.bottom;
      const top = field.top - outer.top, left = field.left - outer.left;
      const pile = origin ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-pile]'))
        .find((el) => el.dataset.playPile === origin)?.getBoundingClientRect() : undefined;
      // Over the seats, veiled meanwhile, is room for more than the box holds.
      const next = { left, width: field.width, top, height: Math.max(0, floor - field.top), '--game-stage-head': `${Math.max(0, top - FIT.pad)}px`,
        ...pile ? { '--game-stage-from': `${pile.left + pile.width / 2 - field.left}px ${pile.top + pile.height / 2 - field.top}px` } : {} } as CSSProperties;
      setStageBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
    };
    measure();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(frame);
    const flow = stageFoot?.querySelector('[data-flow]');
    if (flow) observer?.observe(flow);
    return () => observer?.disconnect();
  }, [staged, leaving, origin, box, model, stageFoot]);
  // A drawer or viewer opening takes over from the preview.
  const covered = Boolean(opened) || Boolean(overlay);
  useEffect(() => {
    if (!covered) return;
    if (timer.current) clearTimeout(timer.current);
    setShown(null);
  }, [covered]);
  const counterCard = counters ? cards.get(counters.id) : undefined;
  const hand = <HandView hand={model.hand} scroll={fit?.handScroll ?? false} inPlay={!opening} />;
  return <PlayContext.Provider value={context}>
    <div ref={root} tabIndex={-1} className={`${surface.surface} ${styles.table}`} role="region" aria-label={label} data-play-table=""
      data-dragging={dragging ? '' : undefined} data-drawer={aside || undefined} data-highlight={highlight ? '' : undefined}
      onPointerOver={pointerOver}
      onContextMenu={(e) => {
        // Cards, piles and seats open their own menus; controls keep theirs.
        const target = e.target as HTMLElement;
        if (!onTableMenu || e.defaultPrevented || target.closest('button, input, textarea, select, a, aside, [role="menu"], [role="dialog"], [data-play-overlay]')) return;
        e.preventDefault();
        onTableMenu(e.clientX, e.clientY);
      }}
      onKeyDown={(e) => {
        // Escape closes an open overlay first, then the stack opened from its
        // peek, then clears the selection, then returns to the viewer's board.
        if (e.key === 'Escape' && !e.defaultPrevented && overlay && onOverlayDismiss) {
          e.preventDefault();
          onOverlayDismiss();
        }
        else if (e.key === 'Escape' && !e.defaultPrevented && listed) {
          e.preventDefault();
          closeList();
        }
        // An open stage takes Esc for View table; the board under it stays.
        else if (e.key === 'Escape' && !e.defaultPrevented && !stageOpenNow && (selected.size || board)) {
          e.preventDefault();
          if (selected.size) select([], 'replace');
          else setFocus(null);
        }
        else if (!e.defaultPrevented && moveFocus(e.currentTarget, e.target as HTMLElement, e.key)) e.preventDefault();
      }}>
      <div ref={layout} className={styles.layout} style={sizing} data-play-layout="" data-reveal={model.handReveal ?? 'peek'} data-seats={seats.length > 0 || undefined} data-prompt={prompted || undefined}
        data-stage={stage ? stage.open ? 'open' : 'shut' : undefined}>
        {/* The last shown seat's colour stays while the felt fades back. */}
        <div className={styles.felt} aria-hidden="true" data-play-felt="" data-seat={board ? '' : undefined}
          style={{ '--game-seat': `var(--game-seat-${matTone.current})` } as CSSProperties} />
        {seats.length > 0 && <div ref={band} className={styles.seats} role="group" aria-label="Players" data-play-seats="">
          {seats.flatMap(({ seat, shown, readOnly, self, player, handle }, i) => [...i === firstBreak && peek ? [peek] : [], <PlaySeatView key={seat.id} seat={seat} attached={attached.filter((on) => on.seat === seat.id)}
            width={fit?.seatWidths[i]} cells={fit?.seatCells} rowStart={fit?.seatBreaks[i]} peeking={peeking} plain={plain} lit={lit === seat.id || selectedSeats.has(seat.id) || Boolean(litSeats?.has(seat.id)) || (!rollAnchor && rollSeat === seat.id)} self={self} shown={shown} readOnly={readOnly} handle={handle}
            // The viewer's chip returns to their own board; another shown board's chip unshows it.
            onShow={shown && (self || player) ? undefined : self || shown ? () => setFocus(null) : seat.battlefield && !seat.out ? () => setFocus(seat.id) : undefined} />]).concat(firstBreak < 0 && peek ? [peek] : [])}
        </div>}
        {seats.length > 0 && <PlayHorizon band={band}
          layoutKey={seats.map(({ seat }, i) => `${seat.id}:${seat.active ? 1 : 0}:${fit?.seatWidths[i] ?? ''}`).join()} />}
        {opening ? <div className={styles.opening}>
          {hand}
          {prompt && <div className={styles.openingPrompt} data-play-opening-prompt=""><TableVoid>{prompt}</TableVoid></div>}
        </div> : <>
          <Battlefield seat={board} order={[front, ...rest].flat().map((lane) => `${lane.id}=${laneOrder(lane, candidateSplit(adapter))}`).join('|')}>
            {joinRows([front, ...rest], fit?.rows ?? (settings.rows === 2 ? 2 : 3))
              .map((row, r) => <div key={r} className={styles.row} data-play-row="">
                {row.map((lane, i) => <LaneView key={lane.id} lane={lane} seat={board?.id} gap={fit?.gaps[r]?.[i]} wrap={fit?.wraps[r]} />)}
              </div>)}
          </Battlefield>
          {prompted && <div ref={promptRef} className={styles.prompt} data-play-prompt=""><TableVoid>{prompt}</TableVoid></div>}
          <div className={styles.handRow}>{hand}</div>
          {model.player.pool && <PlayManaPoolView className={mana.shelf} pool={model.player.pool} label={`${model.player.name}: mana pool`}
            onAdjust={adapter.adjustMana && ((delta) => adapter.adjustMana!(delta))} />}
        </>}
        <aside ref={railRef} className={styles.rail} aria-label={`${board?.name ?? model.player.name}: command zone and piles`} data-play-rail=""
          style={{ '--game-rail-stacks': zones.length + piles.length } as CSSProperties}>
          {/* The shown board's own zones, else the viewer's, set back while another board is shown. */}
          {zones.length > 0 && <div className={styles.zones} data-dim={board && !board.zones ? '' : undefined}>
            {zones.map((zone) => <ZoneView key={zone.id} zone={zone} />)}
          </div>}
          {/* The shown board's own piles stay bright; the viewer's are set back. */}
          <div className={styles.piles} data-dim={board && !piles.every((pile) => pile.seat === board.id) ? '' : undefined}>{piles.map((pile) => <PileView key={pile.id} pile={pile}
            open={Boolean(overlay) && overlayPlacement !== 'dock' && overlayAnchor === pile.id} />)}</div>
        </aside>
        {rollNotice !== undefined && <TableDice result={rollNotice?.outcome} landedId={landedDiceId} turn={turn}
          onLand={(id) => {
            setLandedDiceId(id);
            if (rollNotice?.outcome.id === id) rollNotice.onLand?.(id);
          }}
          onClear={(id) => { if (rollNotice?.outcome.id === id) rollNotice.onDone(id); }} />}
        {rollNotice && <PlayRollNotice key={rollNotice.outcome.id} frame={layout} outcome={rollNotice.outcome}
          anchor={rollAnchor} dockSeat={rollSeat} early={rollNotice.early} announce={announceRoll}
          diceLanded={landedDiceId === rollNotice.outcome.id} onLand={rollNotice.onLand} onDone={rollNotice.onDone} />}
        {/* A reveal waits for a roll, and for an open zone chooser it would cover. */}
        {revealNotice && !rollNotice && !overlay && <PlayRevealNotice key={revealNotice.reveal.id} frame={layout} reveal={revealNotice.reveal}
          announce={announceRoll} onDone={revealNotice.onDone} onRoom={onRevealRoom} />}
        {(rollNotice !== undefined || revealNotice !== undefined) && <div className={styles.rollAnnouncement} role="status" aria-live="polite" aria-atomic="true">
          {rollAnnouncement && <span key={rollAnnouncement.id}>{rollAnnouncement.message}</span>}
        </div>}
        {stage && <div className={styles.veil} aria-hidden="true" />}
        {stage && <div ref={stageRef} className={styles.stage} data-open={stage.open || undefined} data-from={origin ? '' : undefined} inert={!stage.open} aria-hidden={!stage.open || undefined}
          style={stageBox ?? { opacity: 0 }}>{stage.content}</div>}
        {stage && !prompted && !opening && <div ref={stageBarRef} className={`${styles.prompt} ${styles.stageBar}`} data-play-prompt="">
          <TableVoid>{stage.bar}</TableVoid></div>}
        {overlay && overlayPlacement === 'pile' && <div className={styles.scrim} aria-hidden="true" />}
        {overlay && <div ref={overlayRef} className={styles.overlay} data-play-overlay="" data-dock={overlayPlacement === 'dock' || undefined}
          data-below={overlayBelow || undefined} style={overlayBox ?? { opacity: 0 }}>{overlay}</div>}
      </div>
      {aside && <aside ref={asideRef} id={opened?.id} className={styles.drawer} aria-label={opened ? opened.title : 'Stack'}
        data-bare={!opened || opened.bare || undefined}
        // In play it ends with the felt, over the hand's shelf (as .handRow sizes it).
        style={fit && !opening ? { '--game-felt-end': `calc(${fit.hand}px * 1.396 + 1.75rem)` } as CSSProperties : undefined}>
        {listed && <PlayStack id={listId} zone={listed} order={stackOrder} dots={stackDots} onPoint={setPointed} action={<>
          {stackAction}
          <button type="button" className={`${styles.close} ${styles.stackClose}`} aria-label="Close stack" onClick={closeList}><PlayIcon name="close" /></button>
        </>} />}
        {opened && !opened.bare && <header className={styles.drawerHead}>
          <h2>{opened.title}</h2>
          <button type="button" className={styles.close} aria-label={`Close ${opened.title}`} onClick={opened.onClose}><PlayIcon name="close" /></button>
        </header>}
        {opened && <div className={styles.drawerBody} data-fill={opened.fill || undefined}>{opened.content}</div>}
      </aside>}
      {listed && <PlayStackArrows table={root} cards={listed.cards} pointed={pointed} />}
      {tip && tipEffects && <div ref={tipRef} className={styles.tip} style={tipBox ?? { opacity: 0 }}><PlayEffectTip effects={tipEffects} cards={'cards' in tip.at ? tip.at.cards : []} /></div>}
      {live && dock && (overlayPlacement !== 'card' || !onOverlayDismiss) && !dragging && !menu && !counters && <PlayPreview key={live.id} card={live} dock={dock} alternate={alternate}
        textOnly={settings.textCards} effects={model.effects} offers={adapter.candidate?.(live.id)?.offers} onHold={hold}
        onMeasure={(height) => setFrameHeight((prev) => prev?.id === live.id && prev.height === height ? prev : { id: live.id, height })} />}
      {menu && menuItems.length > 0 && <PlayMenu key={`${menu.target.id}:${menu.x}:${menu.y}`} label={menuLabel}
        items={withPanels(menuItems, () => { pendingCounters.current = menu.target; })}
        x={menu.x} y={menu.y} beside={menu.beside} returnFocus={menu.element} onClose={(inside) => {
          const target = pendingCounters.current;
          pendingCounters.current = null;
          // The panel opens once the menu has handed focus back to the card.
          if (target) openCounters(target.id, menu.element, target.ids);
          else if (inside && !menu.pile) refocus.current = menu.target.id;
          setMenu(null);
        }} />}
      {counters && counterCard && adapter.counterKinds && <PlayCounterPanel key={counters.id}
        title={counters.ids.length > 1 ? `${counters.ids.length} selected: counters` : `${counterCard.face.name}: counters`}
        anchor={counters.element} rows={adapter.counterKinds(counters.id)} suggestions={adapter.otherCounters}
        onStep={adapter.adjustCounter && ((key, delta) => adapter.adjustCounter!(counters.ids, key, delta))}
        onOther={adapter.adjustCounter && ((name) => adapter.adjustCounter!(counters.ids, name, 1))}
        onClose={() => setCounters(null)} />}
    </div>
  </PlayContext.Provider>;
}

/** Arrow keys move focus between cards: left and right along a row (the
 * hand is the last row), up and down to the nearest card in the next row.
 * The preview follows focus. Returns whether focus moved. */
function moveFocus(table: HTMLElement, from: HTMLElement, key: string): boolean {
  const step = key === 'ArrowLeft' ? -1 : key === 'ArrowRight' ? 1 : key === 'ArrowUp' ? -1 : key === 'ArrowDown' ? 1 : 0;
  if (!step || !from.hasAttribute('data-play-card')) return false;
  const bands = Array.from(table.querySelectorAll<HTMLElement>('[data-play-row], [data-play-hand]'))
    .map((band) => Array.from(band.querySelectorAll<HTMLElement>('[data-play-card]')))
    .filter((cards) => cards.length > 0);
  const at = bands.findIndex((cards) => cards.includes(from));
  if (at < 0) return false;
  let to: HTMLElement | undefined;
  if (key === 'ArrowLeft' || key === 'ArrowRight') {
    const cards = bands[at]!;
    to = cards[cards.indexOf(from) + step];
  } else {
    const box = from.getBoundingClientRect(), x = box.left + box.width / 2;
    const distance = (card: HTMLElement) => { const b = card.getBoundingClientRect(); return Math.abs(b.left + b.width / 2 - x); };
    to = bands[at + step]?.reduce((best, card) => distance(card) < distance(best) ? card : best);
  }
  if (!to) return false;
  to.focus();
  return true;
}

/** Menu items that open a table panel get their action here. */
function withPanels(items: readonly PlayMenuItem[], counters: () => void): readonly PlayMenuItem[] {
  return items.map((item) => item.opens === 'counters' ? { ...item, onSelect: counters, keepOpen: false }
    : item.items ? { ...item, items: withPanels(item.items, counters) } : item);
}

function menuTitle(target: PlayMenuTarget, cards: ReadonlyMap<string, PlayCard>): string {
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

/** The battlefield background: a drag-box selects, a plain click clears. */
function Battlefield({ children, seat, order }: { children: ReactNode; seat?: PlaySeat | undefined;
  /** Every lane's slots in order (laneOrder): a change slides the whole board's cards. */
  order: string }) {
  const { select } = usePlay();
  // Dropped between lanes (in a row gap), the host picks the card's row.
  const drop = useDrop(seat ? { zone: 'battlefield', seat: seat.id } : { zone: 'battlefield' }, false);
  const field = drop.ref;
  // Board-wide, as a lane that grows narrows the one beside it.
  useSlide(field, order, FIELD_SLOTS);
  const start = useRef<{ x: number; y: number; additive: boolean } | null>(null);
  const [box, setBox] = useState<{ left: number; top: number; width: number; height: number } | null>(null);
  function local(x0: number, y0: number, x1: number, y1: number) {
    const element = field.current!, rect = element.getBoundingClientRect();
    return {
      left: Math.min(x0, x1) - rect.left + element.scrollLeft, top: Math.min(y0, y1) - rect.top + element.scrollTop,
      width: Math.abs(x1 - x0), height: Math.abs(y1 - y0),
    };
  }
  function down(e: PointerEvent<HTMLDivElement>) {
    if (e.button !== 0 || e.pointerType === 'touch') return;
    if ((e.target as HTMLElement).closest('[data-play-card], button, input, a, [data-play-keep]')) return;
    start.current = { x: e.clientX, y: e.clientY, additive: e.ctrlKey || e.metaKey || e.shiftKey };
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent<HTMLDivElement>) {
    const s = start.current;
    if (!s || (!box && Math.hypot(e.clientX - s.x, e.clientY - s.y) < 5)) return;
    setBox(local(s.x, s.y, e.clientX, e.clientY));
  }
  function up(e: PointerEvent<HTMLDivElement>) {
    const s = start.current;
    start.current = null;
    if (!s) return;
    if (!box) { if (!s.additive) select([], 'replace'); return; }
    setBox(null);
    const left = Math.min(s.x, e.clientX), right = Math.max(s.x, e.clientX), top = Math.min(s.y, e.clientY), bottom = Math.max(s.y, e.clientY);
    const ids: string[] = [];
    for (const slot of field.current!.querySelectorAll<HTMLElement>('[data-play-ids]')) {
      const card = slot.querySelector(':scope > [data-play-card]')?.getBoundingClientRect();
      // A split's tapped part counts only where its edge shows, past the untapped card.
      const shown = slot.hasAttribute('data-edge') ? slot.parentElement?.querySelector(':scope > :not([data-tapped]) > [data-play-card]')?.getBoundingClientRect().right ?? -Infinity : -Infinity;
      if (card && card.right > left && Math.max(card.left, shown) < right && card.bottom > top && card.top < bottom) ids.push(...decodeHandles(slot.dataset.playIds));
    }
    select(ids, s.additive ? 'add' : 'replace');
  }
  // Another player's board lies on their mat (the felt takes their colour).
  return <div ref={field} className={styles.field} data-play-field="" role="group" aria-label={seat ? `${seat.name}: battlefield` : 'Battlefield'}
    {...drop.state}
    onPointerDown={down} onPointerMove={move} onPointerUp={up}
    onPointerCancel={() => { start.current = null; setBox(null); }}
    // Lanes overlap rather than scroll; a corner button at the edge must not
    // scroll the board sideways when it takes focus.
    onScroll={(e) => { if (e.currentTarget.scrollLeft) e.currentTarget.scrollLeft = 0; }}>
    {children}
    {box && <span className={styles.box} style={box} aria-hidden="true" />}
  </div>;
}

function LaneView({ lane, zone = 'battlefield', gap = FIT.slotGap, wrap, seat }: {
  lane: PlayLane; zone?: string;
  /** The shown seat whose board this lane is on. */
  seat?: string | undefined;
  /** The fitted gap between slots; below FIT.slotGap the cards overlap. */
  gap?: number | undefined;
  /** The row overlaps as far as it may and still wraps (play-fit wraps). */
  wrap?: boolean | undefined;
}) {
  const drop = useDrop({ zone, lane: lane.id, ...(seat ? { seat } : {}) }, true);
  const { adapter } = usePlay();
  const groups = groupCards(lane.cards, candidateSplit(adapter));
  // Tapping part of a stack splits its slot (and untapping merges it),
  // replacing the focused card's node: focus follows the card to its new slot.
  const focused = useRef<string | null>(null);
  useLayoutEffect(() => {
    const id = focused.current, element = drop.ref.current;
    if (!id || !element) return;
    const active = element.ownerDocument.activeElement;
    if (active && active !== element.ownerDocument.body) return;
    const slot = Array.from(element.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]'))
      .find((el) => decodeHandles(el.dataset.playIds).includes(id));
    focused.current = null;
    slot?.querySelector<HTMLElement>(':scope > [data-play-card]')?.focus({ preventScroll: true });
  });
  // Past touching, a whole tapped card's follower shifts RATIO times as far (play-fit laneGaps).
  // An empty lane has no card to take the shift back, so it takes none: a few px more would wrap the lane beside it.
  const shift = groups.length ? Math.min(0, gap - FIT.slotGap) : 0, wide = gap < 0 ? gap * RATIO - FIT.slotGap : shift;
  return <div ref={drop.ref} className={styles.lane} role="group" aria-label={lane.label} data-play-lane=""
    data-overlap={shift < 0 || undefined} data-wrap={wrap || undefined}
    style={shift < 0 ? { '--game-lane-shift': `${shift}px`, '--game-lane-wide': `${wide}px` } as CSSProperties : undefined} {...drop.state}
    onFocus={(e) => { focused.current = (e.target as HTMLElement).closest<HTMLElement>('[data-play-card]')?.dataset.playId ?? null; }}
    onBlur={(e) => {
      // A real blur leaves the card in place; a node React removed does not count.
      const target = e.target;
      queueMicrotask(() => { if (target.isConnected) focused.current = null; });
    }}>
    {groups.map((group) => {
      const { card, ids, attacks, spent } = group, parts = tappedParts(group);
      return <Fragment key={ids[0]}>
        {drop.before === ids[0] && drop.gap}
        {/* A stack with some cards tapped stays one slot: the tapped ones
            lie turned behind the untapped, each part its own stack. */}
        {parts ? <div className={styles.split} data-play-slot="" data-play-first={ids[0]}
          data-stacked={parts.some((part) => part.ids.length > 1) || undefined}>
          {parts.map((part, i) => <PlayCardView key={part.ids[0]} card={part.card} zone={zone} group={part.ids} attacks={part.attacks} spent={part.spent} edge={i === 1} />)}
        </div> : <PlayCardView card={card} zone={zone} group={ids} attacks={attacks} spent={spent} />}
      </Fragment>;
    })}
    {/* An empty lane needs no caret: the whole lane lights as the target. */}
    {drop.before === null && groups.length > 0 && drop.gap}
  </div>;
}

/** A lane's slot order, by each slot's first card and its tapped count. */
function laneOrder(lane: PlayLane, split: PlayStackSplit | undefined) {
  return groupCards(lane.cards, split).map(({ ids, cards }) => `${ids[0]}:${cards.filter((c) => c.tapped).length}`).join(' ');
}

/** The slots a field's slide moves: each lane's own. */
const FIELD_SLOTS = ':scope [data-play-lane] > [data-play-slot]';

/** Each slot's left edge in `scope`, by its first card. */
function slotLefts(scope: HTMLElement, slots: string) {
  const origin = scope.getBoundingClientRect().left;
  return new Map(Array.from(scope.querySelectorAll<HTMLElement>(slots),
    (slot) => [slot.dataset.playFirst ?? '', slot.getBoundingClientRect().left - origin]));
}

/** Each card's place, by the cards its slot holds, and whether it is tapped. */
function cardPlaces(scope: HTMLElement) {
  return Array.from(scope.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]'), (slot) => {
    const node = slot.querySelector<HTMLElement>(':scope > [data-play-card]');
    const rect = node?.getBoundingClientRect();
    return { slot, node, ids: decodeHandles(slot.dataset.playIds), tapped: slot.hasAttribute('data-tapped'),
      x: rect ? rect.left + rect.width / 2 : 0, y: rect ? rect.top + rect.height / 2 : 0 };
  });
}

/** Centred cards (a hand, or a board whose lanes share rows) that gain,
 * lose, reorder, tap or untap slide to their new places (FLIP) rather than
 * jumping, those that only move as a lane beside theirs grows or narrows
 * among them; the old places are read during render, before React changes
 * the cards. A card that comes to a new slot, such as part of a stack turning
 * behind the rest, slides there from where its cards were, turning if they
 * tapped or untapped. `slots` selects the slots that slide, in `scope`. */
function useSlide(scope: { readonly current: HTMLElement | null }, order: string, slots = ':scope > [data-play-slot]') {
  const committed = useRef(order);
  const first = useRef<{ lefts: Map<string, number>; cards: ReturnType<typeof cardPlaces> } | null>(null);
  if (order !== committed.current && scope.current && !first.current) first.current = { lefts: slotLefts(scope.current, slots), cards: cardPlaces(scope.current) };
  useLayoutEffect(() => {
    const from = first.current, element = scope.current;
    committed.current = order;
    first.current = null;
    if (!from || !element || typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    // Every new place is read before any slide starts, as a slide moves what it measures.
    const to = slotLefts(element, slots), cards = cardPlaces(element), shifts = new Map<HTMLElement, number>();
    for (const slot of element.querySelectorAll<HTMLElement>(slots)) {
      const was = from.lefts.get(slot.dataset.playFirst ?? ''), now = to.get(slot.dataset.playFirst ?? '');
      shifts.set(slot, was !== undefined && now !== undefined && Math.abs(was - now) > .5 ? was - now : 0);
    }
    const old = new Set(from.cards.map(({ node }) => node));
    // A new card slides with its whole slot (badges, count and edges) from
    // the old place of the cards that changed, preferring those that tapped
    // or untapped, and its card turns between the two.
    const turns = cards.flatMap((card) => {
      if (!card.node || old.has(card.node)) return [];
      const sources = from.cards.filter((was) => was.ids.some((id) => card.ids.includes(id)));
      const source = sources.find((was) => was.tapped !== card.tapped) ?? sources[0];
      if (!source) return [];
      let outer: HTMLElement | null = card.slot;
      while (outer && outer !== element && !shifts.has(outer)) outer = outer.parentElement;
      // A slot that is itself the lane's takes this slide in place of the lane's.
      const lane = outer && outer !== card.slot ? shifts.get(outer) ?? 0 : 0;
      if (outer === card.slot) shifts.set(outer, 0);
      const dx = source.x - card.x - lane, dy = source.y - card.y;
      return source.tapped !== card.tapped || Math.abs(dx) > .5 || Math.abs(dy) > .5 ? [{ slot: card.slot, node: card.node, dx, dy, from: source.tapped, to: card.tapped }] : [];
    });
    for (const [slot, shift] of shifts) if (shift) slot.animate?.([{ transform: `translateX(${shift}px)` }, { transform: 'none' }], { duration: 160, easing: 'ease-out', id: SLIDE });
    for (const { slot, node, dx, dy, from: was, to: now } of turns) {
      slot.animate?.([{ translate: `${dx}px ${dy}px` }, { translate: '0px 0px' }], { duration: 160, easing: 'ease-out', id: SLIDE });
      if (was !== now) node.animate?.([{ transform: `rotate(${was ? 90 : 0}deg)` }, { transform: `rotate(${now ? 90 : 0}deg)` }], { duration: 160, easing: 'ease-out', id: SLIDE });
    }
  });
}

/** `target`, reached over EASE_MS when it changes from one height to another;
 * at once when motion is reduced, or when either is 0 (the row comes or goes)
 * unless `edges`. */
function useEase(target: number, edges = false): number {
  const [value, setValue] = useState(target);
  const now = useRef(target);
  useLayoutEffect(() => {
    const from = now.current;
    if (from === target) return;
    const set = (to: number) => { now.current = to; setValue(to); };
    if ((!edges && (!from || !target)) || typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) { set(target); return; }
    let frame = 0, start: number | null = null;
    const step = (time: number) => {
      start ??= time;
      const t = Math.min(1, (time - start) / EASE_MS);
      // Eased in and out, so no one frame carries most of the change.
      set(t < 1 ? from + (target - from) * (1 - Math.cos(Math.PI * t)) / 2 : target);
      if (t < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [target]);
  // The row coming or going applies in this very render.
  return edges || (target && value) ? value : target;
}
const EASE_MS = 220;

/** A rail stack's label and count, above its cards. */
function StackHead({ label, count }: { label: string; count: number }) {
  return <span className={styles.stackHead} aria-hidden="true">
    <span className={styles.stackLabel}>{label}</span><span className={styles.stackCount}>{count}</span>
  </span>;
}

/** Fits the rail's zone cards to their names: no card is narrower than its
 * longest name word or cost (`--game-rail-word`), and each card covered by
 * the next shows its whole name as a band above it (`--game-band`). The rail
 * budgets those bands (`--game-rail-bands`) at that narrowest width, where
 * names wrap most, so its cards never depend on their own size. */
function useRailNames(rail: { readonly current: HTMLElement | null }, key: string) {
  useLayoutEffect(() => {
    const box = rail.current;
    if (!box) return;
    const ctx = box.ownerDocument.createElement('canvas').getContext('2d');
    const fit = () => {
      const names = [...box.querySelectorAll<HTMLElement>('[data-play-cascade] [data-face-name]')];
      const text = names[0]?.closest<HTMLElement>('[data-face-text]');
      if (!ctx || !text) { box.style.removeProperty('--game-rail-word'); box.style.removeProperty('--game-rail-bands'); return; }
      const css = getComputedStyle(text), font = getComputedStyle(names[0]!);
      ctx.font = `${font.fontStyle} ${font.fontWeight} ${font.fontSize} ${font.fontFamily}`;
      const pad = parseFloat(css.paddingInlineStart) + parseFloat(css.paddingInlineEnd);
      const line = parseFloat(font.lineHeight) || parseFloat(font.fontSize) * 1.25;
      const top = parseFloat(css.paddingBlockStart), gap = parseFloat(css.rowGap) || 0;
      const words = names.map((name) => (name.textContent ?? '').split(/\s+/).filter(Boolean));
      const cost = Math.max(0, ...names.map((name) => (name.nextElementSibling as HTMLElement | null)?.offsetWidth ?? 0));
      const inner = Math.ceil(Math.max(cost, ...words.flat().map((word) => ctx.measureText(word).width))) + 1;
      // Each covered name wrapped greedily at the narrowest inner width.
      const lines = (list: string[]) => {
        let n = 0, at = '';
        for (const word of list) {
          if (at && ctx.measureText(`${at} ${word}`).width <= inner) at = `${at} ${word}`;
          else { n += 1; at = word; }
        }
        return n;
      };
      const bands = names.reduce((sum, name, i) => name.closest('[data-play-slot]')?.nextElementSibling ? sum + top + lines(words[i]!) * line + gap : sum, 0);
      box.style.setProperty('--game-rail-word', `${inner + pad}px`);
      box.style.setProperty('--game-rail-bands', `${Math.ceil(bands)}px`);
      for (const name of names) {
        const slot = name.closest<HTMLElement>('[data-play-slot]');
        slot?.style.setProperty('--game-band', `${name.offsetTop + name.offsetHeight + gap}px`);
      }
    };
    fit();
    const observer = new ResizeObserver(fit);
    // Slots, not names: a face rebuilt by its art or the text setting keeps its slot.
    for (const slot of box.querySelectorAll('[data-play-cascade] > [data-play-slot]')) observer.observe(slot);
    void box.ownerDocument.fonts?.ready.then(fit);
    return () => observer.disconnect();
  }, [rail, key]);
}

/** A small zone of the viewer's, such as the command zone, in the rail: its
 * cards at pile size, several cascading so each name shows (pointing at one
 * raises it whole); empty, a faint card-sized space. */
function ZoneView({ zone }: { zone: PlayZone }) {
  const drop = useDrop({ zone: zone.id }, false);
  const emblems = zone.emblems ?? [];
  const count = zone.cards.length + emblems.length;
  const label = `${zone.label}, ${zone.cards.length} ${zone.cards.length === 1 ? 'card' : 'cards'}`;
  return <div ref={drop.ref} className={styles.stack} role="group" aria-label={emblems.length ? `${label}, ${emblems.length} ${emblems.length === 1 ? 'emblem' : 'emblems'}` : label}
    data-empty={count === 0 || undefined} {...drop.state}>
    <StackHead label={zone.label} count={count} />
    {zone.cards.length > 0 && <div className={styles.cascade} data-play-cascade="">
      {zone.cards.map((card) => <PlayCardView key={card.id} card={card} zone={zone.id} size="mini" />)}
    </div>}
    {emblems.map((emblem) => <EmblemView key={emblem.id} emblem={emblem} zone={zone.id} />)}
    {!count && <span className={styles.ghost} aria-hidden="true" />}
  </div>;
}

/** Public text stays readable by keyboard and touch, without making the emblem a card target. */
function EmblemView({ emblem, zone }: { emblem: NonNullable<PlayZone['emblems']>[number]; zone: string }) {
  const { adapter, actable } = usePlay();
  const { id, name, text } = emblem;
  const actions = actable(id) ? adapter.menu({ id, ids: [id], group: [id], zone }) : [];
  return <details className={styles.emblem}>
    <summary>Emblem <strong>{name}</strong></summary>
    <div>{text}</div>
    {actions.map((action) => <button key={action.id} type="button" disabled={action.disabled} onClick={() => action.onSelect?.()}>{action.label}</button>)}
  </details>;
}

/** In play the hand fans on a gentle arc, flattening from 8 cards to flat at
 * FAN_FLAT (PlayTable.module.css shapes it from each card's index and the count). */
const FAN_FLAT = 12;

/** Reordering the hand reads like the battlefield: while a card is held
 * over the hand it leaves its place and the cards beside the pointer slide
 * apart to open a card-wide gap (no slide under reduced motion). */
function HandView({ hand, scroll, inPlay }: { hand: PlayZone; scroll: boolean; inPlay: boolean }) {
  const { dragging } = usePlay();
  const drop = useDrop({ zone: hand.id }, true);
  const n = hand.cards.length;
  // A hand card held over the hand gives up its place to the gap.
  const over = drop.before !== undefined;
  const lifted = (id: string) => over && Boolean(dragging?.includes(id));
  // The fan turns each card for the order the drop will leave, so none turns again as it lands.
  const order = over ? previewOrder(hand.cards.map((card) => card.id), dragging ?? [], drop.before ?? null) : hand.cards.map((card) => card.id);
  const fan = inPlay && order.length < FAN_FLAT;
  useSlide(drop.ref, `${hand.cards.map((card) => lifted(card.id) ? `(${card.id})` : card.id).join(' ')}|${String(drop.before)}`);
  return <div ref={drop.ref} className={styles.hand} role="group" data-play-hand="" aria-label={`${hand.label}, ${n} cards`}
    data-scroll={scroll || undefined} data-fan={fan || undefined} style={{ '--game-fan-n': order.length } as CSSProperties}
    {...drop.state}>
    {hand.cards.map((card) => <Fragment key={card.id}>
      {drop.before === card.id && drop.gap}
      <PlayCardView card={card} zone={hand.id} size="hand" lifted={lifted(card.id)} style={{ '--game-fan-i': order.indexOf(card.id) } as CSSProperties} />
    </Fragment>)}
    {drop.before === null && drop.gap}
    {inPlay && n > 0 && <span className={styles.handCount} aria-hidden="true" title={`${n} in hand`}>{n}</span>}
  </div>;
}

/** The hand's order once `moving` drops before `before` (last when null):
 * the dragged cards leave their places and take the gap's. */
function previewOrder(ids: readonly string[], moving: readonly string[], before: string | null) {
  const rest = ids.filter((id) => !moving.includes(id)), at = before === null ? rest.length : rest.indexOf(before);
  return [...rest.slice(0, at), ...moving, ...rest.slice(at)];
}

/** How a lit effect touches a closed pile: as its top card's role when that
 * card is lit, else as the role of any lit card inside it. */
function pileLit(pile: PlayPile, lit: PlayContextValue['lit']): 'source' | 'target' | undefined {
  if (!lit) return undefined;
  const roles = [pile.top?.id, ...pile.ids ?? []].flatMap((id) => id ? lit(id) ?? [] : []);
  return (pile.top && lit(pile.top.id)) || (roles.includes('source') ? 'source' : roles[0]);
}

/** A pile in the rail: its label and count above its top card (a back for a
 * hidden library), or a faint card-sized space when empty. `open` marks the
 * pile whose viewer is showing; its press closes it. A pile holding the
 * host's candidates is ringed and counts them on its corner. */
function PileView({ pile, open }: { pile: PlayPile; open: boolean }) {
  const play = usePlay();
  const drop = useDrop({ zone: pile.id }, false);
  const top = pile.top;
  const text = play.settings.textCards || !top?.face.image;
  const empty = pile.count === 0;
  const hasMenu = (play.adapter.pileMenu?.(pile.id).length ?? 0) > 0;
  const choices = pileCandidates([pile], play.adapter);
  const lit = pileLit(pile, play.lit);
  return <div ref={drop.ref} className={`${styles.stack} ${styles.pile}`} data-play-pile={pile.id} data-empty={empty || undefined}
    data-open={open || undefined} data-candidates={choices || undefined} {...drop.state}>
    <StackHead label={pile.label} count={pile.count} />
    <button type="button" className={styles.pileCard} data-play-id={top?.id} data-lit={lit}
      aria-label={`${pile.label}, ${pile.count} ${pile.count === 1 ? 'card' : 'cards'}${top ? `, ${pile.revealed ? 'revealed' : ''} top card ${seenFaceDown(top) ? `${seenFaceDown(top)!.name}, face down` : top.face.name}`.replace(',  ', ', ') : ''}${choices ? `, ${choices} to choose` : ''}. ${open ? 'Close' : 'Open'}`}
      disabled={!play.adapter.openPile}
      data-drag={pile.dragId ? '' : undefined}
      onPointerDown={(e) => { if (pile.dragId) play.beginDrag(e, [pile.dragId]); }}
      onClick={() => { play.hover(null, null); play.adapter.openPile?.(pile.id); }}
      onContextMenu={(e) => {
        e.preventDefault();
        play.hover(null, null);
        if (hasMenu) play.openPileMenu(pile.id, e.clientX, e.clientY, e.currentTarget);
        else play.adapter.openPile?.(pile.id);
      }}
      onKeyDown={(e) => {
        if (!hasMenu || !(e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) return;
        e.preventDefault();
        const box = e.currentTarget.getBoundingClientRect();
        play.openPileMenu(pile.id, box.left + box.width / 2, box.top + box.height / 2, e.currentTarget);
      }}
      onPointerEnter={(e) => { if (top && e.pointerType !== 'touch' && !dragQuiet(e.currentTarget)) play.hover(top, e.currentTarget); }}
      onPointerLeave={() => { if (top) play.hover(null, null); }}>
      {empty ? null
        : top && pile.revealed ? <>
          <PlayFaceView face={top.face} textOnly={text} />
          <span className={styles.eye} aria-hidden="true"><PlayIcon name="eye" /></span>
        </>
        // A face-down top card, such as one exiled face down, shows its back
        // unless the viewer may look at it.
        : top && !top.faceDown ? <PlayFaceView face={top.face} textOnly={text} />
        : top && seenFaceDown(top) ? <><PlayFaceView face={seenFaceDown(top)!} textOnly={text || !seenFaceDown(top)!.image} /><FaceDownMark /></>
        : <span className={styles.back} aria-hidden="true" />}
      {choices > 0 && <span className={styles.pileChoices} aria-hidden="true"><PlayIcon name="target" />{choices}</span>}
    </button>
  </div>;
}
