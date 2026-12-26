import { defaultLook, Playmat, TableLookContext } from './TableLook.tsx';
import { useCallback, useContext, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { PlayContext, type PlayContextValue } from './play-context.ts';
import { guardAdapter, viewerModel, type PlayAdapter, type PlayMenuTarget, type PlaySettings } from './play-adapter.ts';
import type { PlayEffect } from './play-effect-model.ts';
import { Board, PlayPanorama, type Panorama } from './PlayPanorama.tsx';
import type { PlayBlock, PlayDrawer, PlayFace, PlayTableModel, PlayZone } from './play-model.ts';
import type { PlayRollOutcome } from './PlayRollNotice.tsx';
import type { PlayReveal } from './PlayRevealNotice.tsx';
import { PlayCastsView, type PlayCasts } from './PlayCasts.tsx';
import { TableVoid } from './TableVoid.tsx';
import { PlaySeatView } from './PlaySeat.tsx';
import { PlayHorizon } from './PlayHorizon.tsx';
import { PlayBlockLines, PlayFundLines } from './PlayBlockLines.tsx';
import { PlayStackArrows, type PlayStackDot, type PlayStackOrder } from './PlayStack.tsx';
import { FIT } from './play-fit.ts';
import { PlayAnswer } from './PlayAnswer.tsx';
import { PlayStackButton, StackFlight, useStackArrivals, type StackPeek } from './PlayStackButton.tsx';
import { PlayManaPoolView } from './PlayMana.tsx';
import mana from './PlayMana.module.css';
import { useRailNames, useSlide } from './play-table-motion.ts';
import { HandView, moveFocus, OpeningField, PlayTableRail } from './PlayTableZones.tsx';
import { PlayTableDrawer, PlayTableNotices, PlayTablePopups } from './PlayTablePanels.tsx';
import { useOverlayBox, usePreviewDock, useStageBox, useTableStage } from './use-play-placements.ts';
import { useStackDrawer, useTableLayout, useTableSeats } from './use-play-layout.ts';
import { menuTitle, useTableControls, useTableEffects, useTableHover } from './use-play-table.ts';
import surface from './surface.module.css';
import styles from './PlayTable.module.css';

/** The mana pool's most width, in px, with lines of words under it. */
const POOL_MOST = 208;
const NO_BLOCKS: readonly PlayBlock[] = [];

export interface PlayTableProps {
  model: PlayTableModel;
  adapter: PlayAdapter;
  settings: PlaySettings;
  selected: ReadonlySet<string>;
  onSelectionChange: (ids: ReadonlySet<string>) => void;
  /** The card under the pointer or focus, for host hotkeys. */
  onHoverChange?: ((id: string | null) => void) | undefined;
  /** Give choosing targets, attackers and blockers precedence over link lighting. */
  choosing?: boolean;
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
  /** Puts the stack's button in the room the host's top bar keeps for it (a
   * portal into TableBarStack's element). */
  stackSlot?: ((button: ReactNode) => ReactNode) | undefined;
  /** A control in the stack section's header and its button's preview, such as "Resolve top". */
  stackAction?: ReactNode;
  /** The live table's pass dots in the stack header, in priority order. */
  stackDots?: readonly PlayStackDot[] | null | undefined;
  /** How long a new stack object travels from its player, in ms; 0 puts it there at once. */
  stackFlight?: number | undefined;
  /** The viewer may answer the stack now: its top object stands open by
   * itself, until this ends or they put that object away. */
  answering?: boolean | undefined;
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
  /** Opponent boards above the viewer, in the order chosen at this table. */
  panorama?: Panorama | undefined;
  /** The seat whose board is shown at full size in place of the viewer's,
   * or null for the viewer's own. Uncontrolled when undefined. View state
   * only: the table never asks the host to keep it. */
  focus?: string | null | undefined;
  onFocusChange?: ((seat: string | null) => void) | undefined;
  /** Esc leaves the shown board open for the host, which has a newer step to take back. */
  keepFocus?: boolean | undefined;
  /** An effect to light: its source and the cards it applies to stand out
   * and the rest of the table dims; a seat whose board is not shown lights
   * its chip when it holds one of them or the effect applies to its player. */
  highlight?: PlayEffect | null | undefined;
  rollNotice?: { outcome: PlayRollOutcome; early: boolean; clear?: boolean; onLand?: (id: number) => void; onDone: (id: number) => void } | null | undefined;
  /** Cards a player revealed, shown under their seat chip after any roll. */
  revealNotice?: { reveal: PlayReveal; onDone: (id: number) => void } | null | undefined;
  /** What other players cast, listed beside the hand. */
  casts?: PlayCasts | null | undefined;
  /** The viewer puts that list away. */
  onCastsDismiss?: (() => void) | undefined;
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
   * browse, which only shows a pile, closes whole instead, and a host that
   * keeps the stage's steps takes one back first. */
  readonly onToggle: () => void;
  /** The stage's decision bar, for a host with no prompt row (the
   * playtester): it floats where the prompt row sits, the board unchanged. */
  readonly bar?: ReactNode;
  /** The pile it opened from (the Gallery): it grows out of that pile. */
  readonly origin?: string | null | undefined;
}

/** A shown board's name while a question is open: it stays a button, and the board stays. */
const stay = () => {};

/** The interactive single-seat table: battlefield lanes, hand, piles, player
 * panel, hover preview, card menu and side drawer. The host supplies the
 * model and decides what every gesture means. */
export function PlayTable({ model: given, adapter: host, settings, selected, onSelectionChange, onHoverChange, choosing = false, alternate = false, renderText,
  label = 'Table', stackSlot, stackOrder, stackAction, stackDots, stackFlight = 320, answering = false, turn, prompt, overlay, overlayAnchor, overlayPlacement = 'pile', onOverlayDismiss, dockHeight = 320, drawer, panorama, focus, onFocusChange, keepFocus = false, highlight, rollNotice, revealNotice, casts, onCastsDismiss, onTableMenu, stage: given_stage = null }: PlayTableProps) {
  const root = useRef<HTMLDivElement>(null), stageRef = useRef<HTMLDivElement>(null), listedRef = useRef<PlayZone | null>(null);
  const [draggedSeat, setDraggedSeat] = useState<string | null>(null);
  const [peek, setPeek] = useState<StackPeek | null>(null);
  const view = useMemo(() => viewerModel(host, given), [host, given]);
  const model = view.model, actable = view.actable, side = model.player.id, viewer = model.viewer;
  const mine = useCallback((seat: string | undefined) => seat === undefined || side === undefined || seat === side || seat === viewer, [side, viewer]);
  const adapter = useMemo(() => guardAdapter(host, actable), [host, actable]);
  const { focusId, setFocus, dragging, draggingStack, setDragging, over, setOver, pointed, setPointed, menu, setMenu, counters, setCounters, pendingCounters, shown, setShown, dock, setDock, frameHeight, setFrameHeight, timer, showing, shownRef, access, cards, hoverChange, select } = useTableControls({
    model, view, actable, selected, onSelectionChange, onHoverChange, focus, onFocusChange,
  });
  const { lit, hover, inspect, hold, yields, beginDrag, registerDrop, refocus, pointerOver } = useTableHover({
    root, model, cards, settings, setShown, timer, showing, shownRef, hoverChange, setDragging, setOver,
  });
  const openMenu = useCallback((target: PlayMenuTarget, x: number, y: number, element: HTMLElement, longPress = false) => {
    if (!longPress && !adapter.menu(target).length) return;
    if (!element.hasAttribute('data-play-card')) { setMenu({ target, x, y, element }); return; }
    const box = element.getBoundingClientRect();
    setMenu({ target, longPress, x: box.right + 6, y: Math.max(box.top, Math.min(y, box.bottom - 24)), element, beside: { left: box.left - 6, right: box.right + 6 } });
  }, [adapter]);
  const openPileMenu = useCallback((id: string, x: number, y: number, element: HTMLElement) => {
    if (!adapter.pileMenu?.(id).length) return;
    setMenu({ target: { id, ids: [], group: [], zone: id }, x, y, element, pile: id });
  }, [adapter]);
  const openCounters = useCallback((id: string, element: HTMLElement, all: readonly string[] = [id]) => {
    const ids = all.filter(actable);
    if (!actable(id) || !ids.length) return;
    const card = element.hasAttribute('data-play-card') ? element
      : element.closest('[data-play-slot]')?.querySelector<HTMLElement>(':scope > [data-play-card]') ?? element;
    setCounters({ id, ids, element: card });
  }, [actable]);
  const { light, lighting, effectLit, marks, tip, showTip, tipEffects, tipRef, tipBox } = useTableEffects({ root, model, settings, highlight });
  const stackZone = model.stack?.id ?? null;
  const [linked, setLinked] = useState<ReadonlySet<string> | null>(null);
  const context = useMemo<PlayContextValue>(() => ({
    linked: choosing ? null : linked, setLinked: choosing ? undefined : setLinked,
    cards, adapter, settings, selected, select, hover, yields, inspect, openMenu, openPileMenu, stackZone, dragging, draggingStack, beginDrag, registerDrop, over, openCounters,
    counting: counters?.id ?? null, renderText, actable, mine, lit: effectLit, light, marks, tip: showTip,
  }), [linked, choosing, cards, adapter, settings, selected, select, hover, yields, inspect, openMenu, openPileMenu, stackZone, dragging, draggingStack, beginDrag, registerDrop, over, openCounters, counters, renderText, actable, mine, effectLit, light, marks, showTip]);

  const opening = model.handReveal === 'full';
  const revealShown = Boolean(revealNotice && !rollNotice && !overlay && !opening);
  const { layout, overlayRef, box, tableWidth, prompted, promptRef, band, promptRow, revealRoom, setRevealRoom, setNoticeRoom, noticeRow } = useTableLayout({
    root, overlay: Boolean(overlay), onOverlayDismiss, opening, prompt: Boolean(prompt), revealShown,
  });
  const { shownSeat, seats, litSeats, attached, selectedSeats, rollSeat, rollAnchor, landedDiceId, setLandedDiceId, rollAnnouncement, announceRoll, listOpen, setListOpen, fit, fitted, plain, sizing } = useTableSeats({
    model, view, adapter, settings, access, cards, selected, focusId, visibleSeats: panorama?.seats, opening, lighting, rollNotice, band, box, tableWidth, promptRow, revealShown, revealRoom, noticeRow, setNoticeRoom,
  });
  useSlide(band, seats.map(({ seat }) => seat.designations.filter((d) => d.active).map((d) => d.key).join()).join('|'), '[data-play-title]');
  const [stageBox, setStageBox] = useState<CSSProperties | null>(null);
  usePreviewDock({ root, layout, stageRef, shown, choosing, linked, setShown, setDock, model, adapter, box, cards, alternate, frameHeight, stageBox, givenStage: given_stage });
  const { overlayBox, overlayBelow } = useOverlayBox({ layout, overlayRef, promptRef, overlay, overlayAnchor, overlayPlacement, dockHeight, box, model });
  const { stage, staged, origin, stageBarRef, stageOpenNow } = useTableStage({ root, layout, stageRef, listedRef, givenStage: given_stage });

  const live = shown ? cards.get(shown.card.id) ?? shown.card : null;
  const menuLabel = menu?.pile ? [...model.piles, ...(shownSeat?.seat.piles ?? [])].find((pile) => pile.id === menu.pile)?.label ?? menu.pile
    : menu ? menuTitle(menu.target, cards) : '';
  const actions = menu ? (menu.pile ? adapter.pileMenu?.(menu.pile) ?? [] : adapter.menu(menu.target)) : [];
  const pressed = menu?.longPress && cards.get(menu.target.id);
  const menuItems = pressed && pressed.links?.length
    ? [...actions, { id: 'inspect', label: 'Inspect', onSelect: () => inspect(pressed, menu.element) }] : actions;
  const menuGone = menu !== null && menuItems.length === 0;
  useEffect(() => { if (menuGone) setMenu(null); }, [menuGone]);
  // A roll can come from a card on another board. Follow the roller, not the anchor.
  const roller = rollNotice?.outcome.seat ?? rollSeat;
  const look = useContext(TableLookContext);
  const board = shownSeat?.seat, zones = board?.zones ?? model.player.zones, piles = board?.piles ?? model.piles;
  const railRef = useRef<HTMLElement>(null);
  // The pool's lines take the room the hand, centred in the field's column, leaves beside it.
  const poolRoom = fit && box ? { maxInlineSize: Math.round(Math.max(FIT.rail, Math.min(POOL_MOST, FIT.rail
    + (box.width - 3 * FIT.pad - FIT.rail - fit.hand - fit.handStep * Math.max(0, model.hand.cards.length - 1)) / 2 - FIT.handCount))) } : undefined;
  useRailNames(railRef, zones.map((zone) => [...zone.cards.map((card) => `${card.id}:${card.face.name}`), ...(zone.emblems ?? []).map((emblem) => `${emblem.name}:${emblem.text}`)].join(',')).join('|'));
  const matTone = useRef(1);
  if (board) matTone.current = board.tone ?? 1;
  const stack = model.stack;
  // Only the player opens and closes the stack: emptying leaves it as it is.
  const listed = stack && listOpen ? stack : null;
  const { stackButton, asideRef, listId, closeList, focusList } = useStackDrawer({ listed, listedRef, setListOpen });
  // Put away by hand, an object stays away, also when it is on top again.
  const [away, setAway] = useState<readonly string[]>([]);
  const top = stack?.cards.at(-1);
  const answerable = answering && top && !listed && !opening && !staged && !away.includes(top.id) ? top : null;
  const { arrivals, landed } = useStackArrivals(stack?.cards ?? [], stackFlight, listed ? 'list' : answerable ? 'answer' : 'button');
  const answer = arrivals.flying.length && arrivals.place !== 'answer' ? null : answerable;
  const opened = drawer?.open ? drawer : null, aside = Boolean(opened || listed), leaving = staged && !given_stage;
  useStageBox({ layout, stageBarRef, promptRef, staged, leaving, origin, box, model, setStageBox });
  const covered = Boolean(opened) || Boolean(overlay);
  useEffect(() => {
    if (!covered) return;
    if (timer.current) clearTimeout(timer.current);
    setShown(null);
  }, [covered]);
  const counterCard = counters ? cards.get(counters.id) : undefined;
  const hand = <HandView hand={model.hand} scroll={fit?.handScroll ?? false} inPlay={!opening} fitted={opening ? undefined : fitted} />;
  return <PlayContext.Provider value={context}>
    <div ref={root} tabIndex={-1} className={`${surface.surface} ${styles.table}`} role="region" aria-label={label} data-play-table=""
      data-dragging={dragging ? '' : undefined} data-drawer={aside || undefined} data-highlight={highlight ? '' : undefined}
      onPointerOver={pointerOver}
      onPointerDownCapture={(e) => { if (e.pointerType === 'touch' && shown?.asked) hover(null, null); }}
      onContextMenu={(e) => {
        const target = e.target as HTMLElement;
        if (!onTableMenu || e.defaultPrevented || target.closest('button, input, textarea, select, a, aside, [role="menu"], [role="dialog"], [data-play-overlay]')) return;
        e.preventDefault();
        onTableMenu(e.clientX, e.clientY);
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && !e.defaultPrevented && overlay && onOverlayDismiss) { e.preventDefault(); onOverlayDismiss(); }
        else if (e.key === 'Escape' && !e.defaultPrevented && listed) { e.preventDefault(); closeList(); }
        else if (e.key === 'Escape' && !e.defaultPrevented && !stageOpenNow && (selected.size || (board && !keepFocus))) {
          e.preventDefault();
          if (selected.size) select([], 'replace');
          else setFocus(null);
        }
        else if (!e.defaultPrevented && moveFocus(e.currentTarget, e.target as HTMLElement, e.key)) e.preventDefault();
      }}>
      <div ref={layout} className={styles.layout} style={sizing} data-play-layout="" data-reveal={model.handReveal ?? 'peek'} data-seats={seats.length > 0 || undefined} data-prompt={prompted || undefined}
        data-stage={stage ? stage.open ? 'open' : 'shut' : undefined}>
        <div className={styles.felt} aria-hidden="true" data-play-felt="" data-seat={board ? '' : undefined}
          style={{ '--game-seat': `var(--game-seat-${matTone.current})` } as CSSProperties}>{!panorama && <Playmat seat={board ? 'opponent' : 'viewer'} />}</div>
        {seats.length > 0 && <div ref={band} className={styles.seats} role="group" aria-label="Players" data-play-seats="">
          {seats.map(({ seat, shown, readOnly, self, player, handle }, i) => <PlaySeatView key={seat.id} seat={seat} attached={attached.filter((on) => on.seat === seat.id)}
            width={fit?.seatWidths[i]} cells={fit?.seatCells} plain={plain} lit={lit?.includes(seat.id) || selectedSeats.has(seat.id) || Boolean(litSeats?.has(seat.id)) || (!rollAnchor && rollSeat === seat.id)} self={self} shown={shown} readOnly={readOnly} handle={handle}
            visible={!!panorama && (self || panorama.seats.includes(seat.id))} onDragSeat={panorama && !self && seat.battlefield ? setDraggedSeat : undefined}
            onShow={shown && (self || player) ? undefined : shown && adapter.deciding && !panorama ? stay : self || shown && !adapter.deciding ? () => setFocus(null) : seat.battlefield && !seat.out ? () => setFocus(seat.id) : undefined} />)}
        </div>}
        {seats.length > 0 && <PlayHorizon band={band}
          layoutKey={seats.map(({ seat }, i) => `${seat.id}:${seat.active ? 1 : 0}:${fit?.seatWidths[i] ?? ''}`).join()} />}
        {opening ? <OpeningField drops={Boolean(model.openingSeats)}>
          {hand}
          {prompt && <div className={styles.openingPrompt} data-play-opening-prompt=""><TableVoid>{prompt}</TableVoid></div>}
        </OpeningField> : <>
          {panorama ? <PlayPanorama model={model} panorama={panorama} onHome={() => setFocus(null)} dragged={draggedSeat} />
            : <Board seat={board} rows={board?.battlefield ?? model.battlefield} fit={fit} />}
          {prompted && <div ref={promptRef} className={styles.prompt} data-play-prompt=""><TableVoid>{prompt}</TableVoid></div>}
          <div className={styles.handRow}>{hand}</div>
          {model.player.pool && <PlayManaPoolView className={mana.shelf} style={poolRoom} pool={model.player.pool} label={`${model.player.name}: mana pool`}
            onAdjust={adapter.adjustMana && ((delta) => adapter.adjustMana!(delta))} />}
        </>}
        <PlayTableRail railRef={railRef} label={`${board?.name ?? model.player.name}: command zone and piles`} board={board} zones={zones} piles={piles}
          overlayOpen={Boolean(overlay) && overlayPlacement !== 'dock'} overlayAnchor={overlayAnchor} />
        <TableLookContext.Provider value={roller && roller !== model.player.id ? defaultLook : look}>
          <PlayTableNotices layout={layout} rollNotice={rollNotice} revealNotice={revealNotice} turn={turn} overlay={overlay}
            rollAnchor={rollAnchor} rollSeat={rollSeat} landedDiceId={landedDiceId} setLandedDiceId={setLandedDiceId}
            rollAnnouncement={rollAnnouncement} announceRoll={announceRoll} setRevealRoom={setRevealRoom} />
        </TableLookContext.Provider>
        {casts && !opening && <PlayCastsView casts={casts} layout={layout} onDismiss={onCastsDismiss} />}
        {stage && <div className={styles.veil} aria-hidden="true" />}
        {stage && <div ref={stageRef} className={styles.stage} data-open={stage.open || undefined} data-from={origin ? '' : undefined} inert={!stage.open} aria-hidden={!stage.open || undefined}
          style={stageBox ?? { opacity: 0 }}>{stage.content}</div>}
        {stage && !prompted && !opening && <div ref={stageBarRef} className={`${styles.prompt} ${styles.stageBar}`} data-play-prompt="">
          <TableVoid>{stage.bar}</TableVoid></div>}
        {overlay && overlayPlacement === 'pile' && <div className={styles.scrim} aria-hidden="true" />}
        {overlay && <div ref={overlayRef} className={styles.overlay} data-play-overlay="" data-dock={overlayPlacement === 'dock' || undefined}
          data-below={overlayBelow || undefined} style={overlayBox ?? { opacity: 0 }}>{overlay}</div>}
      </div>
      <PlayTableDrawer root={root} asideRef={asideRef} aside={aside} opened={opened} listed={listed} listId={listId} fitHand={fit?.hand ?? null}
        opening={opening} stackOrder={stackOrder} stackDots={stackDots} stackAction={stackAction} pointed={pointed} setPointed={setPointed} closeList={closeList} />
      <PlayTablePopups tip={tip} tipEffects={tipEffects} tipRef={tipRef} tipBox={tipBox} live={live} covered={shown?.covered} dock={dock}
        overlayPlacement={overlayPlacement} onOverlayDismiss={onOverlayDismiss} dragging={dragging} menu={menu} menuLabel={menuLabel}
        menuItems={menuItems} pendingCounters={pendingCounters} openCounters={openCounters} refocus={refocus} setMenu={setMenu}
        counters={counters} counterCard={counterCard} setCounters={setCounters} adapter={adapter} model={model}
        alternate={alternate} hold={hold} setFrameHeight={setFrameHeight} />
      {!opening && <PlayBlockLines table={root} blocks={model.blocks ?? NO_BLOCKS} />}
      {!opening && model.funds && <PlayFundLines table={root} funds={model.funds} />}
      {answer && <PlayAnswer key={answer.id} table={root} layout={layout} zone={stack!} card={answer} lines={!peek && !arrivals.flying.length}
        onClose={() => setAway([...away, answer.id])} onOpen={() => setListOpen(true)} />}
      {peek && stack && <PlayStackArrows table={root} source={peek.source} cards={[...stack.cards, ...stackOrder?.cards ?? []]} shown={[peek.shown]} />}
    </div>
    {stack && stackSlot?.(<><PlayStackButton zone={stack} order={stackOrder} arrivals={arrivals} open={Boolean(listed)} list={listId} button={stackButton} action={stackAction}
      onPeek={setPeek} onToggle={(keyboard) => { focusList.current = keyboard && !listed; setListOpen(!listed); }} />
      {arrivals.flying.map(({ key, card }) => <StackFlight key={key} table={root} button={stackButton} id={key} card={card} own={mine(card.seat)} ms={stackFlight} onLand={landed} />)}</>)}
  </PlayContext.Provider>;
}
