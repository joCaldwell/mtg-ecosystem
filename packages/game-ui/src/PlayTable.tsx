import { Fragment, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type DragEvent, type PointerEvent, type ReactNode } from 'react';
import { PLAY_DRAG_TYPE, PlayContext, usePlay, type PlayContextValue, type PlayTipAt } from './play-context.ts';
import { useDrop } from './play-drop.tsx';
import { attachmentTree, bandSeats, boardSeats, candidateSplit, decodeHandles, fitLane, groupCards, guardAdapter, tappedParts, liveSelection, markGroups, pileCandidates, viewerModel, type PlayAdapter, type PlayCard, type PlayDrawer, type PlayEffect, type PlayFace, type PlayLane, type PlayMenuItem, type PlayMenuTarget, type PlayPile, type PlaySeat, type PlaySettings, type PlayTableModel, type PlayZone } from './play-model.ts';
import { PlayRollNotice, type PlayRollOutcome } from './PlayRollNotice.tsx';
import { PlayRevealNotice, type PlayReveal } from './PlayRevealNotice.tsx';
import { TableDice } from './TableThrow.tsx';
import { TableVoid } from './TableVoid.tsx';
import { PlayCounterPanel } from './PlayCounters.tsx';
import { FaceDownMark, PlayCardView, PlayFaceView, preloadFaces } from './PlayCard.tsx';
import { seenFaceDown } from './play-badges.ts';
import { PlaySeatView } from './PlaySeat.tsx';
import { PlayHorizon } from './PlayHorizon.tsx';
import { PlayEffectTip } from './PlayEffects.tsx';
import { PlayStack, PlayStackArrows, PlayStackPeek, useStackHold, type PlayStackDot, type PlayStackOrder } from './PlayStack.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayMenu } from './PlayMenu.tsx';
import { PlayManaPoolView } from './PlayMana.tsx';
import mana from './PlayMana.module.css';
import { useOverlayDismiss } from './play-dismiss.ts';
import { PlayPreview, PREVIEW_STRIPS, PREVIEW_W, type PreviewDock } from './PlayPreview.tsx';
import { fitCards, FIT, joinRows, RATIO } from './play-fit.ts';
import surface from './surface.module.css';
import styles from './PlayTable.module.css';

const NO_EFFECTS: readonly PlayEffect[] = [];

const HOVER_DELAY_MS = 150;
const HOVER_LINGER_MS = 80;
/** Long enough to reach the preview's attachment chips from the card. */
const HOVER_REACH_MS = 450;
/** A preview narrower than this many times its card's shown width only repeats the card. */
const PREVIEW_GAIN = 1.4;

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
  /** The current turn, any value that changes when it does: once the stack
   * has held anything, its section keeps its place until then, so the board
   * reflows at most once a turn. Without it the section shows only while
   * the stack holds something. */
  stackTurn?: unknown;
  /** The player closed the empty held stack: a host holding its own panel
   * open for the stack releases it too. */
  onStackClose?: () => void;
  /** Whether the stack peeks from the band (a table narrower than
   * FIT.seatEndUntil) instead of opening in the drawer: a host holds no
   * panel of its own open for the stack while it does. */
  onStackPeek?: (peeking: boolean) => void;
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
  /** Esc: closes an open stage to show the table, or opens it again. */
  readonly onToggle: () => void;
  /** The stage's decision bar, for a host with no prompt row (the
   * playtester): it floats where the prompt row sits, the board unchanged. */
  readonly bar?: ReactNode;
  /** The pile it opened from (the Gallery): it grows out of that pile. */
  readonly origin?: string | null | undefined;
}

/** How long a stage that went stays: its exit, and its own bar's void closing. */
const STAGE_CLOSE_MS = 480;

interface Hovered { card: PlayCard; element: HTMLElement; reference?: boolean | undefined }
interface MenuState {
  target: PlayMenuTarget; x: number; y: number; element: HTMLElement; beside?: { left: number; right: number } | undefined;
  /** A pile's menu instead of a card's. */
  pile?: string;
}

/** The interactive single-seat table: battlefield lanes, hand, piles, player
 * panel, hover preview, card menu and side drawer. The host supplies the
 * model and decides what every gesture means. */
export function PlayTable({ model: given, adapter: host, settings, selected, onSelectionChange, onHoverChange, alternate = false, renderText,
  label = 'Table', stackOrder, stackAction, stackDots, stackTurn, onStackClose, onStackPeek, prompt, overlay, overlayAnchor, overlayPlacement = 'pile', onOverlayDismiss, dockHeight = 320, drawer, focus, onFocusChange, highlight, rollNotice, revealNotice, onTableMenu, stage: given_stage = null }: PlayTableProps) {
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
    if (showing.current) setShown({ card, element, reference });
    else timer.current = setTimeout(() => setShown({ card, element, reference }), HOVER_DELAY_MS);
  }, []);
  useEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);
  // A click on a card that shows no menu of its own: its preview at once.
  const inspect = useCallback((card: PlayCard, element: HTMLElement) => {
    if (timer.current) clearTimeout(timer.current);
    target.current = { id: card.id, element };
    if (!textCards.current) preloadFaces(card);
    setShown({ card, element });
  }, []);
  // The pointer on the preview's attachment chips keeps it open.
  const hold = useCallback((held: boolean) => {
    if (timer.current) clearTimeout(timer.current);
    if (!held) timer.current = setTimeout(() => setShown(null), HOVER_LINGER_MS);
  }, []);

  // A menu choice that moves its card: once the table updates, focus follows
  // the card, or rests on the table when the card left it.
  const root = useRef<HTMLDivElement>(null);
  // A drop ends the drag here too: a host that applies the move at once
  // unmounts the dragged card, and dragend on a detached card never reaches
  // React. Capture runs before the target's onDrop, which still reads the drag.
  const isDragging = drag !== null;
  useEffect(() => {
    const doc = root.current?.ownerDocument;
    if (!isDragging || !doc) return;
    const end = () => setDrag(null);
    doc.addEventListener('drop', end, true);
    doc.addEventListener('dragend', end, true);
    return () => {
      doc.removeEventListener('drop', end, true);
      doc.removeEventListener('dragend', end, true);
    };
  }, [isDragging]);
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
    if (t && (!t.element.isConnected || t.element.dataset.playId !== t.id)) {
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

  const effectLit = useMemo(() => {
    if (!highlight) return undefined;
    const roles = new Map<string, 'source' | 'target'>((highlight.cards ?? []).map((id) => [id, 'target']));
    if (highlight.source.id) roles.set(highlight.source.id, 'source');
    return (id: string) => roles.get(id);
  }, [highlight]);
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
    adapter, settings, selected, select, hover, inspect, openMenu, openPileMenu, stackZone, dragging, draggingStack, setDragging, over, setOver, openCounters,
    counting: counters?.id ?? null, renderText, actable, lit: effectLit, marks, tip: showTip,
  }), [adapter, settings, selected, select, hover, inspect, openMenu, openPileMenu, stackZone, dragging, draggingStack, setDragging, over, openCounters, counters, renderText, actable, effectLit, marks, showTip]);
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
  // Below FIT.seatEndUntil (the 80rem container rule) the table is narrow:
  // its own width, which the drawer beside a wider board never changes.
  const [narrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const element = layout.current, table = root.current;
    if (!element || !table) return;
    const measure = () => {
      const width = element.clientWidth, height = element.clientHeight;
      setBox((prev) => prev && prev.width === width && prev.height === height ? prev : { width, height });
      setNarrow(table.clientWidth < FIT.seatEndUntil);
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
    observer.observe(element);
    return () => observer.disconnect();
  }, [prompted]);
  // Every player has a chip in the band, the viewer's among them, in an order
  // that never changes: showing another seat's board only marks its chip.
  const shownSeat = opening ? undefined : access.find(({ seat }) => seat.id === focusId && seat.battlefield && !seat.out);
  const seats = useMemo(() => bandSeats(model, shownSeat?.seat.id, opening).map((entry) => ({ ...entry, readOnly: view.readOnly(entry.seat.id) })),
    [model, shownSeat, opening, view]);
  // The chips an effect lights: its players', and each board not shown that
  // holds its source or a card it applies to.
  const litSeats = useMemo(() => {
    if (!highlight) return null;
    const boards = boardSeats(model), showing = shownSeat?.seat.id ?? model.player.id ?? 'player';
    const seats = new Set(highlight.seats ?? []);
    for (const id of [...(highlight.cards ?? []), ...(highlight.source.id ? [highlight.source.id] : [])]) {
      const board = boards.get(id);
      if (board !== undefined && board !== showing) seats.add(board);
    }
    return seats;
  }, [highlight, model, shownSeat]);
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
  // A narrow table's stack peeks from the band's first row instead of
  // opening the drawer over the board's right side.
  const peeking = narrow && Boolean(model.stack) && seats.length > 0;
  const [listOpen, setListOpen] = useState(false);
  // Before paint, so a host never shows a frame of its own stack panel.
  useLayoutEffect(() => onStackPeek?.(peeking), [peeking, onStackPeek]);
  const fit = useMemo(() => {
    if (!box) return null;
    const split = candidateSplit(adapter);
    const rows = (shownSeat?.seat.battlefield ?? model.battlefield).map((row) => row.map((lane) => fitLane(lane.cards, split)));
    return fitCards({ ...box, rows, hand: model.hand.cards.length, opening, seats: seats.map(({ seat }) => ({ out: Boolean(seat.out) })),
      prompt: prompted ? promptHeight : 0, rowSetting: settings.rows ?? 'auto', peek: peeking });
  }, [box, model, adapter, opening, seats, shownSeat, prompted, promptHeight, settings.rows, peeking]);
  const sizing = (fit ? {
    '--game-card-w': `${fit.card}px`, '--game-hand-w': `${fit.hand}px`, '--game-hand-step': `${fit.handStep}px`,
  } : {}) as CSSProperties;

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
    let top = field?.top ?? inner.top + FIT.pad, bottom = field?.bottom ?? inner.bottom - FIT.inset;
    // A card on an open stage (a Gallery's grid, a look) previews inside its
    // scroller, else from its own top, and above the bar: clear of the
    // stage's heading, tools and bar.
    const onStage = stageRef.current;
    const staging = Boolean(onStage?.hasAttribute('data-open') && onStage.contains(shown.element));
    let scroller: DOMRect | null = null;
    if (onStage && staging) {
      let band: Element | null = shown.element.parentElement;
      while (band && band !== onStage && !/auto|scroll/.test(getComputedStyle(band).overflowY)) band = band.parentElement;
      scroller = band && band !== onStage ? band.getBoundingClientRect() : null;
      const bar = frame.querySelector('[data-play-prompt] [data-play-keep]')?.getBoundingClientRect();
      top = Math.max(top, scroller?.top ?? shown.element.getBoundingClientRect().top);
      bottom = Math.min(bottom, scroller?.bottom ?? bottom, bar ? bar.top - FIT.pad : bottom);
    }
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
    if (width < card.width * PREVIEW_GAIN && !adds) { setDock(null); return; }
    // Collisions use the rendered preview's height once it has one (measured
    // before paint), else the reserve.
    const height = frameHeight?.id === live.id ? frameHeight.height : width * RATIO + PREVIEW_STRIPS;
    const overlap = (x: number) => Math.max(0, Math.min(card.right, x + width) - Math.max(card.left, x))
      * Math.max(0, Math.min(card.bottom, top + height) - Math.max(card.top, top));
    const home = end - width;
    let x = overlap(home) > overlap(start) ? start : home;
    // A stage card previews level with itself: beside its grid where that
    // fits, else beside the card, right before left, anywhere on the veiled
    // table, never on its heading.
    if (staging) {
      const sides = [scroller, card].flatMap((r) => r ? [r.right + FIT.pad, r.left - FIT.pad - width] : []);
      const side = sides.find((at) => at >= inner.left + FIT.pad && at + width <= inner.right - FIT.pad);
      if (side !== undefined) { x = side; top = Math.max(top, Math.min(card.top, bottom - height)); }
    }
    // A face grown past the room left above the bar lies over the bar while it shows.
    const next: PreviewDock = { left: x - outer.left, top: top - outer.top, width, ...(top + height > bottom ? { above: true } : {}) };
    setDock((prev) => prev && prev.left === next.left && prev.top === next.top && prev.width === next.width && prev.above === next.above ? prev : next);
  }, [shown, model, box, cards, alternate, frameHeight]);

  // A viewer opens beside its pile, growing to the left and up from its
  // bottom, or down from its top where that leaves more room.
  const [overlayBox, setOverlayBox] = useState<CSSProperties | null>(null);
  useLayoutEffect(() => {
    const frame = layout.current;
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
  // Back from the table, focus returns to the stage's first card.
  const stageRef = useRef<HTMLDivElement>(null);
  const stageOpen = given_stage?.open;
  const wasOpen = useRef(stageOpen);
  useEffect(() => {
    if (stageOpen && wasOpen.current === false) stageRef.current?.querySelector<HTMLElement>('[data-face]')?.focus({ preventScroll: true });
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
  // The stack shows in the drawer while it holds anything, open or not;
  // on a narrow table only while the player opens it from its peek.
  const busy = Boolean(!opening && stack && (stack.cards.length > 0 || (stackOrder?.cards.length ?? 0) > 0));
  const [held, release] = useStackHold(busy, stackTurn);
  const stacked = stack && !peeking && (busy || (held && stackTurn !== undefined && !opening)) ? stack : null;
  const listed = stack && peeking && listOpen && busy ? stack : null;
  const listedRef = useRef(listed);
  listedRef.current = listed;
  const shownStack = stacked ?? listed;
  // The open list closes as the stack empties, so a later spell never
  // reopens it over a choice.
  if (listOpen && (!busy || !peeking)) setListOpen(false);
  // Triggers to order open the list on a narrow table, so their order shows
  // before it is sent; a list they opened closes once they are stacked.
  const ordering = peeking && Boolean(stackOrder?.cards.length);
  const orderOpened = useRef(false);
  useLayoutEffect(() => {
    if (ordering && !listOpen) { orderOpened.current = true; setListOpen(true); }
    else if (!ordering && orderOpened.current) { orderOpened.current = false; setListOpen(false); }
  }, [ordering]);
  // So does a choice among stack objects alone (PlayAdapter.stackChoice);
  // a list the player opened stays theirs.
  const aiming = peeking && busy && Boolean(adapter.stackChoice);
  const aimOpened = useRef(false);
  useLayoutEffect(() => {
    if (aiming && !listOpen) { aimOpened.current = true; setListOpen(true); }
    else if (!aiming && aimOpened.current) { aimOpened.current = false; setListOpen(false); }
  }, [aiming]);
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
  // A press on the bar or the stage leaves the list open: closing it under
  // the press recentres them, and the click lands beside its button or card.
  // While triggers are ordered only the peek or Esc closes it.
  const listKept = useMemo(() => [peekButton, promptRef, stageBarRef, stageRef], []);
  useOverlayDismiss(asideRef, Boolean(listed), closeList, listKept, ordering);
  // The list hangs under the peek, over the board's right side; opened from
  // the keyboard, focus moves to its first object.
  const [listTop, setListTop] = useState(0);
  const focusList = useRef(false);
  useLayoutEffect(() => {
    const at = peekButton.current, table = root.current;
    if (!listed || !at || !table) return;
    setListTop(Math.round(at.getBoundingClientRect().bottom - table.getBoundingClientRect().top + 6));
    if (focusList.current) asideRef.current?.querySelector<HTMLElement>('[data-play-card]')?.focus({ preventScroll: true });
    focusList.current = false;
  }, [listed, box, fit]);
  const peek = peeking && stack ? <PlayStackPeek key="peek" zone={stack} order={stackOrder} busy={busy} open={Boolean(listed)} list={listId} button={peekButton}
    onToggle={(keyboard) => { focusList.current = keyboard && !listed; aimOpened.current = false; setListOpen(!listed); }} /> : null;
  // The peek closes the band's first row: one keyed list with the seats, so
  // a row that reflows moves it without remounting it.
  const firstBreak = fit?.seatBreaks.indexOf(true) ?? -1;
  // An empty stack held open can be closed for the rest of the turn; focus
  // returns to the table as the drawer goes.
  const closeStack = stacked && !busy ? () => { release(); onStackClose?.(); root.current?.focus({ preventScroll: true }); } : null;
  const opened = drawer?.open ? drawer : null;
  const aside = Boolean(opened || shownStack);
  // The stage spans the board over the battlefield, down to the bar, and
  // ends short of a drawer lying over the board, so it centres on what shows.
  const [stageBox, setStageBox] = useState<CSSProperties | null>(null);
  useLayoutEffect(() => {
    const frame = layout.current;
    if (!staged || !frame) { setStageBox(null); return; }
    const measure = () => {
      const outer = frame.getBoundingClientRect();
      const field = frame.querySelector('[data-play-field]')?.getBoundingClientRect();
      const bar = (stageBarRef.current ?? promptRef.current)?.querySelector('section')?.getBoundingClientRect();
      if (!field) return;
      // The drawer's resting edge from layout: its slide in is a translate.
      const over = asideRef.current, parent = over?.offsetParent?.getBoundingClientRect();
      const edge = over && parent ? parent.left + over.offsetLeft : null;
      const end = over && edge !== null && edge < field.right && edge + over.offsetWidth > field.left ? Math.max(field.left, edge) : field.right;
      const floor = bar?.height ? bar.top - FIT.rowGap : field.bottom;
      const top = field.top - outer.top, left = field.left - outer.left;
      const pile = origin ? Array.from(frame.querySelectorAll<HTMLElement>('[data-play-pile]'))
        .find((el) => el.dataset.playPile === origin)?.getBoundingClientRect() : undefined;
      const next: CSSProperties = { left, width: end - field.left, top, height: Math.max(0, floor - field.top),
        ...pile ? { '--game-stage-from': `${pile.left + pile.width / 2 - field.left}px ${pile.top + pile.height / 2 - field.top}px` } : {} };
      setStageBox((prev) => prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
    };
    measure();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(frame);
    return () => observer?.disconnect();
  }, [staged, origin, box, model, aside]);
  // Below 80rem the drawer lies over the board: it starts under the seat band
  // (as the CSS container rule applies it), so every seat stays in reach.
  const [bandEnd, setBandEnd] = useState(0);
  useLayoutEffect(() => {
    const at = band.current, table = root.current;
    if (aside && at && table) setBandEnd(Math.round(at.getBoundingClientRect().bottom - table.getBoundingClientRect().top + 6));
  }, [aside, box, fit]);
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
        else if (e.key === 'Escape' && !e.defaultPrevented && (selected.size || board)) {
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
          {seats.flatMap(({ seat, shown, readOnly, self, player, handle }, i) => [...i === firstBreak && peek ? [peek] : [], <PlaySeatView key={seat.id} seat={seat}
            width={fit?.seatWidths[i]} cells={fit?.seatCells} rowStart={fit?.seatBreaks[i]} peeking={peeking} lit={lit === seat.id || selectedSeats.has(seat.id) || Boolean(litSeats?.has(seat.id)) || (!rollAnchor && rollSeat === seat.id)} self={self} shown={shown} readOnly={readOnly} handle={handle}
            // The viewer's chip returns to their own board; another shown board's chip unshows it.
            onShow={shown && (self || player) ? undefined : self || shown ? () => setFocus(null) : seat.battlefield && !seat.out ? () => setFocus(seat.id) : undefined} />]).concat(firstBreak < 0 && peek ? [peek] : [])}
        </div>}
        {seats.length > 0 && <PlayHorizon band={band}
          layoutKey={seats.map(({ seat }, i) => `${seat.id}:${seat.active ? 1 : 0}:${fit?.seatWidths[i] ?? ''}`).join()} />}
        {opening ? <div className={styles.opening}>
          {hand}
          {prompt && <div className={styles.openingPrompt}><TableVoid>{prompt}</TableVoid></div>}
        </div> : <>
          <Battlefield seat={board}>
            {joinRows([front, ...rest], fit?.rows ?? (settings.rows === 2 ? 2 : 3))
              .map((row, r) => <div key={r} className={styles.row} data-play-row="">
                {row.map((lane, i) => <LaneView key={lane.id} lane={lane} seat={board?.id} gap={fit?.gaps[r]?.[i]} />)}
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
        {rollNotice !== undefined && <TableDice result={rollNotice?.outcome} landedId={landedDiceId} turn={stackTurn}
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
          announce={announceRoll} onDone={revealNotice.onDone} />}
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
          style={overlayBox ?? { opacity: 0 }}>{overlay}</div>}
      </div>
      {aside && <aside ref={asideRef} id={opened?.id} className={styles.drawer} aria-label={opened ? opened.title : 'Stack'}
        data-bare={!opened || opened.bare || undefined} data-peek={listed && !opened || undefined}
        // In play it ends with the felt, over the hand's shelf (as .handRow sizes it).
        style={{ ...fit && !opening ? { '--game-felt-end': `calc(${fit.hand}px * 1.396 + 1.75rem)` } : {},
          ...bandEnd ? { '--game-band-end': `${bandEnd}px` } : {},
          ...listed && !opened ? { insetBlockStart: Math.max(listTop, bandEnd) } : {} } as CSSProperties}
        onKeyDown={closeStack ? (e) => {
          // From the stack section only, and after an open overlay; a stack
          // opened from its peek closes itself instead.
          if (e.key !== 'Escape' || e.defaultPrevented || overlay || listed || !(e.target as HTMLElement).closest('[data-play-stack]')) return;
          e.preventDefault();
          closeStack();
        } : undefined}>
        {shownStack && <PlayStack id={listed ? listId : undefined} zone={shownStack} order={stackOrder} dots={stackDots} onPoint={setPointed} action={<>
          {stackAction}
          {closeStack && <button type="button" className={`${styles.close} ${styles.stackClose}`} aria-label="Close stack" onClick={closeStack}><PlayIcon name="close" /></button>}
        </>} />}
        {opened && !opened.bare && <header className={styles.drawerHead}>
          <h2>{opened.title}</h2>
          <button type="button" className={styles.close} aria-label={`Close ${opened.title}`} onClick={opened.onClose}><PlayIcon name="close" /></button>
        </header>}
        {opened && <div className={styles.drawerBody} data-fill={opened.fill || undefined}>{opened.content}</div>}
      </aside>}
      {shownStack && <PlayStackArrows table={root} cards={shownStack.cards} pointed={pointed} />}
      {tip && tipEffects && <div ref={tipRef} className={styles.tip} style={tipBox ?? { opacity: 0 }}><PlayEffectTip effects={tipEffects} /></div>}
      {live && dock && overlayPlacement !== 'card' && !dragging && !menu && !counters && <PlayPreview key={live.id} card={live} dock={dock} alternate={alternate}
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
function Battlefield({ children, seat }: { children: ReactNode; seat?: PlaySeat | undefined }) {
  const { select } = usePlay();
  // Dropped between lanes (in a row gap), the host picks the card's row.
  const drop = useDrop(seat ? { zone: 'battlefield', seat: seat.id } : { zone: 'battlefield' }, false);
  const field = drop.ref;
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
    {...drop.state} {...drop.handlers}
    onPointerDown={down} onPointerMove={move} onPointerUp={up}
    onPointerCancel={() => { start.current = null; setBox(null); }}
    // Lanes overlap rather than scroll; a corner button at the edge must not
    // scroll the board sideways when it takes focus.
    onScroll={(e) => { if (e.currentTarget.scrollLeft) e.currentTarget.scrollLeft = 0; }}>
    {children}
    {box && <span className={styles.box} style={box} aria-hidden="true" />}
  </div>;
}

function LaneView({ lane, zone = 'battlefield', gap = FIT.slotGap, seat }: {
  lane: PlayLane; zone?: string;
  /** The shown seat whose board this lane is on. */
  seat?: string | undefined;
  /** The fitted gap between slots; below FIT.slotGap the cards overlap. */
  gap?: number | undefined;
}) {
  const drop = useDrop({ zone, lane: lane.id, ...(seat ? { seat } : {}) }, true);
  const { adapter } = usePlay();
  const groups = groupCards(lane.cards, candidateSplit(adapter));
  useSlide(drop.ref, groups.map(({ ids, cards }) => `${ids[0]}:${cards.filter((c) => c.tapped).length}`).join(' '));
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
  const shift = Math.min(0, gap - FIT.slotGap);
  return <div ref={drop.ref} className={styles.lane} role="group" aria-label={lane.label} data-play-lane=""
    data-overlap={shift < 0 || undefined}
    style={shift < 0 ? { '--game-lane-shift': `${shift}px` } as CSSProperties : undefined} {...drop.state} {...drop.handlers}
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

/** Each slot's left edge in its lane, by its first card. */
function slotLefts(lane: HTMLElement) {
  const origin = lane.getBoundingClientRect().left;
  return new Map(Array.from(lane.querySelectorAll<HTMLElement>(':scope > [data-play-slot]'),
    (slot) => [slot.dataset.playFirst ?? '', slot.getBoundingClientRect().left - origin]));
}

/** Each card's place, by the cards its slot holds, and whether it is tapped. */
function cardPlaces(lane: HTMLElement) {
  return Array.from(lane.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]'), (slot) => {
    const node = slot.querySelector<HTMLElement>(':scope > [data-play-card]');
    const rect = node?.getBoundingClientRect();
    return { slot, node, ids: decodeHandles(slot.dataset.playIds), tapped: slot.hasAttribute('data-tapped'),
      x: rect ? rect.left + rect.width / 2 : 0, y: rect ? rect.top + rect.height / 2 : 0 };
  });
}

/** A centred lane that gains, loses, reorders, taps or untaps cards slides
 * the rest to their new places (FLIP) rather than jumping; the old places are
 * read during render, before React changes the lane. A card that comes to a
 * new slot, such as part of a stack turning behind the rest, slides there
 * from where its cards were, turning if they tapped or untapped. */
function useSlide(lane: { readonly current: HTMLElement | null }, order: string) {
  const committed = useRef(order);
  const first = useRef<{ lefts: Map<string, number>; cards: ReturnType<typeof cardPlaces> } | null>(null);
  if (order !== committed.current && lane.current && !first.current) first.current = { lefts: slotLefts(lane.current), cards: cardPlaces(lane.current) };
  useLayoutEffect(() => {
    const from = first.current, element = lane.current;
    committed.current = order;
    first.current = null;
    if (!from || !element || typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    // Every new place is read before any slide starts, as a slide moves what it measures.
    const to = slotLefts(element), cards = cardPlaces(element), shifts = new Map<HTMLElement, number>();
    for (const slot of element.querySelectorAll<HTMLElement>(':scope > [data-play-slot]')) {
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
      while (outer && outer.parentElement !== element) outer = outer.parentElement;
      // A slot that is itself the lane's takes this slide in place of the lane's.
      const lane = outer && outer !== card.slot ? shifts.get(outer) ?? 0 : 0;
      if (outer === card.slot) shifts.set(outer, 0);
      const dx = source.x - card.x - lane, dy = source.y - card.y;
      return source.tapped !== card.tapped || Math.abs(dx) > .5 || Math.abs(dy) > .5 ? [{ slot: card.slot, node: card.node, dx, dy, from: source.tapped, to: card.tapped }] : [];
    });
    for (const [slot, shift] of shifts) if (shift) slot.animate?.([{ transform: `translateX(${shift}px)` }, { transform: 'none' }], { duration: 160, easing: 'ease-out' });
    for (const { slot, node, dx, dy, from: was, to: now } of turns) {
      slot.animate?.([{ translate: `${dx}px ${dy}px` }, { translate: '0px 0px' }], { duration: 160, easing: 'ease-out' });
      if (was !== now) node.animate?.([{ transform: `rotate(${was ? 90 : 0}deg)` }, { transform: `rotate(${now ? 90 : 0}deg)` }], { duration: 160, easing: 'ease-out' });
    }
  });
}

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
    data-empty={count === 0 || undefined} {...drop.state} {...drop.handlers}>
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
 * over the hand it leaves its place, the cards beside the pointer slide
 * apart to open a card-wide gap, and a dropped card glides from the pointer
 * into that gap (none of it under reduced motion). */
function HandView({ hand, scroll, inPlay }: { hand: PlayZone; scroll: boolean; inPlay: boolean }) {
  const { dragging } = usePlay();
  const drop = useDrop({ zone: hand.id }, true);
  const n = hand.cards.length, fan = inPlay && n < FAN_FLAT;
  // A hand card held over the hand gives up its place to the gap.
  const over = drop.before !== undefined;
  const lifted = (id: string) => over && Boolean(dragging?.includes(id));
  useSlide(drop.ref, `${hand.cards.map((card) => lifted(card.id) ? `(${card.id})` : card.id).join(' ')}|${String(drop.before)}`);
  const landing = useRef<{ ids: readonly string[]; x: number; y: number; at: number } | null>(null);
  const onDrop = (e: DragEvent<HTMLDivElement>) => {
    landing.current = { ids: dragging ?? [], x: e.clientX, y: e.clientY, at: Date.now() };
    drop.handlers.onDrop(e);
  };
  useLayoutEffect(() => {
    const land = landing.current, element = drop.ref.current;
    if (!land || !element) return;
    if (Date.now() - land.at > 1500) { landing.current = null; return; }
    const slot = Array.from(element.querySelectorAll<HTMLElement>(':scope > [data-play-slot]'))
      .find((el) => land.ids.includes(el.dataset.playFirst ?? '') && !el.hasAttribute('data-lifted'));
    if (!slot || over) return;
    landing.current = null;
    if (typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const box = slot.getBoundingClientRect();
    const dx = land.x - (box.left + box.width / 2), dy = land.y - (box.top + box.height / 2);
    slot.animate?.([{ transform: `translate(${dx}px, ${dy}px) scale(.9)` }, { transform: 'none' }], { duration: 200, easing: 'ease-out' });
  });
  return <div ref={drop.ref} className={styles.hand} role="group" data-play-hand="" aria-label={`${hand.label}, ${n} cards`}
    data-scroll={scroll || undefined} data-fan={fan || undefined} style={{ '--game-fan-n': n } as CSSProperties}
    {...drop.state} {...drop.handlers} onDrop={onDrop}>
    {hand.cards.map((card, i) => <Fragment key={card.id}>
      {drop.before === card.id && drop.gap}
      <PlayCardView card={card} zone={hand.id} size="hand" lifted={lifted(card.id)} style={{ '--game-fan-i': i } as CSSProperties} />
    </Fragment>)}
    {drop.before === null && drop.gap}
    {inPlay && n > 0 && <span className={styles.handCount} aria-hidden="true" title={`${n} in hand`}>{n}</span>}
  </div>;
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
  return <div ref={drop.ref} className={`${styles.stack} ${styles.pile}`} data-play-pile={pile.id} data-empty={empty || undefined}
    data-open={open || undefined} data-candidates={choices || undefined} {...drop.state} {...drop.handlers}>
    <StackHead label={pile.label} count={pile.count} />
    <button type="button" className={styles.pileCard} data-play-id={top?.id}
      aria-label={`${pile.label}, ${pile.count} ${pile.count === 1 ? 'card' : 'cards'}${top ? `, ${pile.revealed ? 'revealed' : ''} top card ${seenFaceDown(top) ? `${seenFaceDown(top)!.name}, face down` : top.face.name}`.replace(',  ', ', ') : ''}${choices ? `, ${choices} to choose` : ''}. ${open ? 'Close' : 'Open'}`}
      disabled={!play.adapter.openPile}
      draggable={Boolean(pile.dragId)}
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
      onPointerEnter={(e) => { if (top && e.pointerType !== 'touch') play.hover(top, e.currentTarget); }}
      onPointerLeave={() => { if (top) play.hover(null, null); }}
      onDragStart={(e) => {
        if (!pile.dragId) return;
        e.dataTransfer.setData(PLAY_DRAG_TYPE, JSON.stringify([pile.dragId]));
        e.dataTransfer.effectAllowed = 'move';
        play.hover(null, null);
        play.setDragging([pile.dragId]);
      }}
      onDragEnd={() => play.setDragging(null)}>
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
