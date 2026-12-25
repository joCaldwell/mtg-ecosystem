import { useCallback, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type RefObject } from 'react';
import type { PlayAdapter, PlaySettings } from './play-adapter.ts';
import { useOverlayDismiss } from './play-dismiss.ts';
import { boardSeats, closedIds, playerAttachments, type PlayEffect } from './play-effect-model.ts';
import { fitCards } from './play-fit.ts';
import { bandSeats, candidateCount, candidateSplit, fitLane, pileCandidates } from './play-groups.ts';
import type { PlayCard, PlaySeat, PlayTableModel, PlayZone } from './play-model.ts';
import type { PlayRollOutcome } from './PlayRollNotice.tsx';
import { usePlainSeats } from './PlaySeat.tsx';
import { focusStack } from './PlayStack.tsx';
import { useEase } from './play-table-motion.ts';

/** Measured layout box, overlay dismiss, prompt row height and reveal notice room. */
export function useTableLayout({ root, overlay, onOverlayDismiss, opening, prompt, revealShown }: {
  root: RefObject<HTMLDivElement | null>;
  overlay: boolean;
  onOverlayDismiss: (() => void) | undefined;
  opening: boolean;
  prompt: boolean;
  revealShown: boolean;
}) {
  const layout = useRef<HTMLDivElement>(null);
  const overlayRef = useRef<HTMLDivElement>(null);
  useOverlayDismiss(overlayRef, overlay, onOverlayDismiss);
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
  // In play the prompt takes a row of its own; the cards are fitted to what
  // it leaves, as measured, so none sits under it.
  const prompted = prompt && !opening;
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
  // A reveal over the board's cards: the board makes room under it, easing in
  // and out. The room stays while reveals follow one another, so the board
  // does not bounce between them.
  const [revealRoom, setRevealRoom] = useState(0);
  useLayoutEffect(() => { if (!revealShown) setRevealRoom(0); }, [revealShown]);
  // Never more than the board can give at its smallest cards (fit.spare, with
  // the room it gives now), so no card goes under the prompt.
  const [noticeRoom, setNoticeRoom] = useState(0);
  const noticeRow = useEase(noticeRoom, true);
  return { layout, overlayRef, box, tableWidth, prompted, promptRef, band, promptRow, revealRoom, setRevealRoom, setNoticeRoom, noticeRow };
}

/** Seat band, roll anchor/announcements, card fit sizing and seat-row style. */
export function useTableSeats({ model, view, adapter, settings, access, cards, selected, focusId, visibleSeats, opening, lighting, rollNotice, band, box, tableWidth, promptRow, revealShown, revealRoom, noticeRow, setNoticeRoom }: {
  model: PlayTableModel;
  view: { readOnly: (seat: string) => boolean };
  adapter: PlayAdapter;
  settings: PlaySettings;
  access: readonly { seat: PlaySeat; readOnly: boolean }[];
  cards: ReadonlyMap<string, PlayCard>;
  selected: ReadonlySet<string>;
  focusId: string | null;
  visibleSeats: readonly string[] | undefined;
  opening: boolean;
  lighting: Pick<PlayEffect, 'cards' | 'seats' | 'source'> | null | undefined;
  rollNotice: { outcome: PlayRollOutcome; early: boolean; clear?: boolean; onLand?: (id: number) => void; onDone: (id: number) => void } | null | undefined;
  band: RefObject<HTMLDivElement | null>;
  box: { width: number; height: number } | null;
  tableWidth: number | null;
  promptRow: number;
  revealShown: boolean;
  revealRoom: number;
  noticeRow: number;
  setNoticeRoom: (room: number) => void;
}) {
  // Every player has a chip in the band, the viewer's among them, in an order
  // that never changes: showing another seat's board only marks its chip.
  const shownSeat = opening ? undefined : access.find(({ seat }) => seat.id === focusId && seat.battlefield && !seat.out);
  const seats = useMemo(() => bandSeats(model, shownSeat?.seat.id, opening).map((entry) => ({ ...entry, readOnly: view.readOnly(entry.seat.id) })),
    [model, shownSeat, opening, view]);
  const litSeats = useMemo(() => litSeatsOf(lighting, model, shownSeat?.seat.id, visibleSeats), [lighting, model, shownSeat, visibleSeats]);
  // The cards attached to players, less what is phased out (CR 702.26b).
  const attached = useMemo(() => playerAttachments(model).filter(({ card }) => !card.phasedOut), [model]);
  // So do the players selected cards are attached to.
  const selectedSeats = useMemo(() => new Set([...selected].flatMap((id) => cards.get(id)?.enchanting?.seat ?? [])), [selected, cards]);
  const rollBoard = shownSeat?.seat.id ?? model.player.id ?? 'player';
  const sourceCard = rollNotice?.outcome.source?.card;
  const sourceBoard = useMemo(() => sourceCard ? boardSeats(model).get(sourceCard) : undefined, [model, sourceCard]);
  const rollSeat = sourceBoard ?? rollNotice?.outcome.seat;
  const rollAnchor = sourceCard && !opening && (sourceBoard === rollBoard || (sourceBoard && visibleSeats?.includes(sourceBoard)) || model.stack?.cards.some((card) => card.id === sourceCard))
    ? sourceCard : null;
  const [landedDiceId, setLandedDiceId] = useState<number | null>(null);
  const [rollAnnouncement, setRollAnnouncement] = useState<{ id: number | string; message: string } | null>(null);
  const announceRoll = useCallback((id: number | string, message: string) => {
    setRollAnnouncement((previous) => previous?.id === id ? previous : { id, message });
  }, []);
  const [listOpen, setListOpen] = useState(false);
  // The table's fit, and the one it would have with another hand count.
  const fitted = useMemo(() => {
    if (!box) return undefined;
    const split = candidateSplit(adapter);
    const attacked = !shownSeat?.seat.battlefield && !!model.fronted;
    const rows = (shownSeat?.seat.battlefield ?? model.battlefield).map((row, r) => row.map((lane) => fitLane(lane.cards, split, !!shownSeat?.seat.battlefield || attacked && r === 0)));
    // Blockers come onto the board unannounced (PlayTableModel.fronted): the hand never counts their row.
    const boards = [model.battlefield.slice(model.fronted ? 1 : 0), ...(model.opponents ?? []).flatMap((seat) => seat.battlefield ? [seat.battlefield] : [])];
    const table = { rows: Math.max(model.rowsAhead ?? 0, ...boards.map((board) => board.length)), tucked: Math.max(0, ...boards.flat(2).map((lane) => fitLane(lane.cards).tucked)) };
    return (hand: number) => fitCards({ ...box, rows, table, attacked, hand, opening, seats: seats.map(({ seat }) => ({ out: Boolean(seat.out) })),
      prompt: promptRow, notice: noticeRow, rowSetting: settings.rows ?? 'auto', ...tableWidth ? { handWidth: tableWidth } : {} });
  }, [box, model, adapter, opening, seats, shownSeat, promptRow, noticeRow, settings.rows, tableWidth]);
  const fit = useMemo(() => fitted?.(model.hand.cards.length) ?? null, [fitted, model]);
  const roomWanted = revealShown ? revealRoom : 0;
  const roomCap = fit ? fit.spare + noticeRow : 0;
  useLayoutEffect(() => setNoticeRoom(Math.max(0, Math.min(roomWanted, Math.floor(roomCap)))), [roomWanted, roomCap]);
  const plain = usePlainSeats(band, seats.map(({ seat }, i) => {
    const offer = adapter.candidate?.(seat.id);
    return [seat.id, offer?.short ?? offer?.label ?? '', offer?.price, seat.forecast === null || seat.forecast?.note, fit?.seatWidths[i], fit?.seatCells, shownSeat?.seat.id === seat.id || !offer ? 0 : (visibleSeats?.includes(seat.id) ? 0 : candidateCount(seat.cards, adapter)) + pileCandidates(seat.piles, adapter)].join(':');
  }).join());
  const sizing = {
    ...fit ? { '--game-card-w': `${fit.card}px`, '--game-hand-w': `${fit.hand}px`, '--game-hand-step': `${fit.handStep}px` } : {},
    ...promptRow ? { '--game-prompt-row': `${promptRow}px` } : {},
    ...noticeRow ? { '--game-notice-room': `${noticeRow}px` } : {},
  } as CSSProperties;
  return { shownSeat, seats, litSeats, attached, selectedSeats, rollSeat, rollAnchor, landedDiceId, setLandedDiceId, rollAnnouncement, announceRoll, listOpen, setListOpen, fit, fitted, plain, sizing };
}

/** Stack drawer open/close, keyboard focus handoff and Escape dismissal. */
export function useStackDrawer({ listed, listedRef, setListOpen }: {
  listed: PlayZone | null;
  listedRef: RefObject<PlayZone | null>;
  setListOpen: (open: boolean) => void;
}) {
  listedRef.current = listed;
  const stackButton = useRef<HTMLButtonElement>(null);
  const asideRef = useRef<HTMLElement>(null);
  const listId = useId();
  const closeList = useCallback(() => {
    if (asideRef.current?.ownerDocument.activeElement?.closest('[data-play-stack]')) stackButton.current?.focus({ preventScroll: true });
    setListOpen(false);
  }, []);
  // Only its button, its × or Esc closes the list: like any drawer it narrows the
  // board, so closing it on an outside press would move the board under it.
  useOverlayDismiss(asideRef, Boolean(listed), closeList, true);
  // Opened from the keyboard, focus moves to the list's first object.
  const focusList = useRef(false);
  useLayoutEffect(() => {
    if (!listed) return;
    if (focusList.current) focusStack(asideRef.current);
    focusList.current = false;
  }, [listed]);
  return { stackButton, asideRef, listId, closeList, focusList };
}

/** The chips an effect lights: its players', and each board or pile not
 * shown that holds its source or a card it applies to. */
function litSeatsOf(lighting: Pick<PlayEffect, 'cards' | 'seats' | 'source'> | null | undefined, model: PlayTableModel, shownSeatId: string | undefined, visibleSeats?: readonly string[]): Set<string> | null {
  if (!lighting) return null;
  const boards = boardSeats(model), showing = shownSeatId ?? model.player.id ?? 'player';
  const seats = new Set(lighting.seats ?? []);
  const ids = [...(lighting.cards ?? []), ...(lighting.source.id ? [lighting.source.id] : [])];
  for (const id of ids) {
    const board = boards.get(id);
    if (board !== undefined && board !== showing && !visibleSeats?.includes(board)) seats.add(board);
  }
  // So do a seat's closed piles and command zone holding one of them.
  for (const seat of [{ id: model.player.id ?? 'player', piles: model.piles, zones: model.player.zones }, ...model.opponents ?? []]) {
    if (seat.id === showing) continue;
    const held = closedIds(seat);
    if (ids.some((id) => held.includes(id))) seats.add(seat.id);
  }
  return seats;
}
