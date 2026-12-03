import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type DragEvent, type PointerEvent, type ReactNode } from 'react';
import { carriesPlay, PLAY_DRAG_TYPE, PlayContext, readDrag, usePlay, type PlayContextValue } from './play-context.ts';
import { attachmentTree, decodeHandles, type PlayAdapter, type PlayCard, type PlayDrawer, type PlayFace, type PlayLane, type PlayMenuTarget, type PlayPile, type PlayPlace, type PlaySettings, type PlayTableModel, type PlayZone } from './play-model.ts';
import { PlayCardView, PlayFaceView } from './PlayCard.tsx';
import { PlayerPanel } from './PlayerPanel.tsx';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayMenu } from './PlayMenu.tsx';
import { PlayPreview } from './PlayPreview.tsx';
import { fitCards, type FitLane } from './play-fit.ts';
import surface from './surface.module.css';
import styles from './PlayTable.module.css';

const HOVER_DELAY_MS = 150;
/** The share of a hand card shown at rest: through the type line. */
const HAND_PEEK = .72;
const HOVER_LINGER_MS = 80;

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
  /** A short prompt over the bottom of the battlefield, such as the opening hand. */
  prompt?: ReactNode;
  /** A host panel over the table, such as a zone viewer. */
  overlay?: ReactNode;
  drawer?: PlayDrawer | null | undefined;
}

interface Hovered { card: PlayCard; element: HTMLElement }
interface MenuState { target: PlayMenuTarget; x: number; y: number; element: HTMLElement }

/** The interactive single-seat table: battlefield lanes, hand, piles, player
 * panel, hover preview, card menu and side drawer. The host supplies the
 * model and decides what every gesture means. */
export function PlayTable({ model, adapter, settings, selected, onSelectionChange, onHoverChange, alternate = false, renderText,
  label = 'Table', prompt, overlay, drawer }: PlayTableProps) {
  const [dragging, setDragging] = useState<readonly string[] | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [shown, setShown] = useState<Hovered | null>(null);
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const showing = useRef(false);
  showing.current = shown !== null;
  const cards = useMemo(() => indexCards(model), [model]);
  const hoverChange = useRef(onHoverChange);
  hoverChange.current = onHoverChange;

  const select = useCallback((ids: readonly string[], mode: 'replace' | 'toggle' | 'add') => {
    if (mode === 'replace') { onSelectionChange(new Set(ids)); return; }
    const next = new Set(selected);
    const allIn = ids.every((id) => next.has(id));
    for (const id of ids) {
      if (mode === 'toggle' && allIn) next.delete(id);
      else next.add(id);
    }
    onSelectionChange(next);
  }, [selected, onSelectionChange]);

  // The element the host's hotkey target came from, so a target that leaves
  // the table (or a grouped slot that changes handle) stops being one.
  const target = useRef<{ id: string; element: HTMLElement } | null>(null);
  const hover = useCallback((card: PlayCard | null, element: HTMLElement | null) => {
    if (timer.current) clearTimeout(timer.current);
    target.current = card && element ? { id: card.id, element } : null;
    hoverChange.current?.(card?.id ?? null);
    if (!card || !element) {
      timer.current = setTimeout(() => setShown(null), HOVER_LINGER_MS);
      return;
    }
    if (showing.current) setShown({ card, element });
    else timer.current = setTimeout(() => setShown({ card, element }), HOVER_DELAY_MS);
  }, []);
  useEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);

  // A menu choice that moves its card: once the table updates, focus follows
  // the card, or rests on the table when the card left it.
  const root = useRef<HTMLDivElement>(null);
  const refocus = useRef<string | null>(null);
  useLayoutEffect(() => {
    const id = refocus.current, table = root.current;
    if (!id || !table) return;
    const card = Array.from(table.querySelectorAll<HTMLElement>('[data-play-card]')).find((el) => el.dataset.playId === id);
    const active = table.ownerDocument.activeElement;
    const lost = !active || active === table.ownerDocument.body || !table.contains(active);
    // Focus elsewhere in the table means the player moved on.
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

  // Keep the preview on the live card: its state changes under hotkeys, and it
  // disappears when the card leaves its element.
  useLayoutEffect(() => {
    if (!shown) { setAnchor(null); return; }
    if (!shown.element.isConnected) { setShown(null); return; }
    const box = shown.element.getBoundingClientRect();
    setAnchor((prev) => prev && prev.x === box.x && prev.y === box.y && prev.width === box.width && prev.height === box.height ? prev : box);
  }, [shown, model]);

  const openMenu = useCallback((target: PlayMenuTarget, x: number, y: number, element: HTMLElement) => {
    setMenu({ target, x, y, element });
  }, []);

  const context = useMemo<PlayContextValue>(() => ({
    adapter, settings, selected, select, hover, openMenu, dragging, setDragging, renderText,
  }), [adapter, settings, selected, select, hover, openMenu, dragging, renderText]);

  // Size cards from the measured layout box and what is on the table.
  const layout = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState<{ width: number; height: number } | null>(null);
  useLayoutEffect(() => {
    const element = layout.current;
    if (!element) return;
    const measure = () => {
      const width = element.clientWidth, height = element.clientHeight;
      setBox((prev) => prev && prev.width === width && prev.height === height ? prev : { width, height });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const handShow = model.handReveal === 'full' ? 1 : HAND_PEEK;
  const fit = useMemo(() => {
    if (!box) return null;
    const lane = (zone: PlayZone): FitLane => {
      const groups = groupCards(zone.cards);
      return {
        slots: groups.length,
        tapped: groups.filter(({ card }) => card.tapped).length,
        tucked: Math.max(0, ...groups.map(({ card }) => attachmentTree(card).length)),
      };
    };
    const rows = model.battlefield.map((row) => row.map(lane));
    if (model.stack?.cards.length) rows[0] = [...(rows[0] ?? []), lane(model.stack)];
    return fitCards({ ...box, rows, hand: model.hand.cards.length, handShow, piles: model.piles.map((pile) => pile.count > 0) });
  }, [box, model, handShow]);
  const sizing = {
    '--game-hand-show': handShow,
    ...(fit ? { '--game-card-w': `${fit.card}px`, '--game-hand-w': `${fit.hand}px` } : {}),
  } as CSSProperties;

  const live = shown ? cards.get(shown.card.id) ?? shown.card : null;
  const menuLabel = menu ? menuTitle(menu.target, cards) : '';
  const [front = [], ...rest] = model.battlefield;
  const stack = model.stack;
  return <PlayContext.Provider value={context}>
    <div ref={root} tabIndex={-1} className={`${surface.surface} ${styles.table}`} role="region" aria-label={label} data-dragging={dragging ? '' : undefined}
      data-drawer={drawer?.open || undefined}
      onKeyDown={(e) => { if (e.key === 'Escape' && selected.size && !e.defaultPrevented) select([], 'replace'); }}>
      <div ref={layout} className={styles.layout} style={sizing} data-reveal={model.handReveal ?? 'peek'}>
        <div className={styles.seat}><PlayerPanel player={model.player} /></div>
        <Battlefield>
          <div className={styles.row}>
            {front.map((lane) => <LaneView key={lane.id} lane={lane} />)}
            {stack && (stack.cards.length > 0 || dragging !== null) && <LaneView lane={{ ...stack, cards: stack.cards }} zone={stack.id} stack />}
          </div>
          {rest.map((row, index) => <div key={index} className={styles.row}>
            {row.map((lane) => <LaneView key={lane.id} lane={lane} />)}
          </div>)}
        </Battlefield>
        {prompt && <div className={styles.prompt}>{prompt}</div>}
        <HandView hand={model.hand} />
        <div className={styles.piles}>{model.piles.map((pile) => <PileView key={pile.id} pile={pile} />)}</div>
        {overlay && <div className={styles.overlay}>{overlay}</div>}
      </div>
      {drawer?.open && <aside className={styles.drawer} aria-label={drawer.title}>
        <header className={styles.drawerHead}>
          <h2>{drawer.title}</h2>
          <button type="button" className={styles.close} aria-label={`Close ${drawer.title}`} onClick={drawer.onClose}><PlayIcon name="close" /></button>
        </header>
        <div className={styles.drawerBody}>{drawer.content}</div>
      </aside>}
      {live && anchor && !dragging && !menu && <PlayPreview card={live} anchor={anchor} alternate={alternate}
        textOnly={settings.textCards} />}
      {menu && <PlayMenu key={`${menu.target.id}:${menu.x}:${menu.y}`} label={menuLabel} items={adapter.menu(menu.target)}
        x={menu.x} y={menu.y} returnFocus={menu.element} onClose={(inside) => {
          if (inside) refocus.current = menu.target.id;
          setMenu(null);
        }} />}
    </div>
  </PlayContext.Provider>;
}

function menuTitle(target: PlayMenuTarget, cards: ReadonlyMap<string, PlayCard>): string {
  const name = cards.get(target.id)?.face.name ?? 'Card';
  if (target.ids.length > 1) return `${target.ids.length} selected`;
  return target.group.length > 1 ? `${target.group.length} × ${name}` : name;
}

function indexCards(model: PlayTableModel): Map<string, PlayCard> {
  const map = new Map<string, PlayCard>();
  const add = (card: PlayCard) => { map.set(card.id, card); card.attachments?.forEach(add); };
  for (const row of model.battlefield) for (const lane of row) lane.cards.forEach(add);
  model.hand.cards.forEach(add);
  model.stack?.cards.forEach(add);
  for (const zone of model.player.zones) zone.cards.forEach(add);
  for (const pile of model.piles) if (pile.top) add(pile.top);
  return map;
}

/** Equal stack keys in a lane share one slot at the first card's position;
 * the last card is on top. */
function groupCards(cards: readonly PlayCard[]): { card: PlayCard; ids: string[] }[] {
  const groups: PlayCard[][] = [], byKey = new Map<string, PlayCard[]>();
  for (const card of cards) {
    const existing = card.stackKey ? byKey.get(card.stackKey) : undefined;
    if (existing) { existing.push(card); continue; }
    const group = [card];
    if (card.stackKey) byKey.set(card.stackKey, group);
    groups.push(group);
  }
  return groups.map((group) => ({ card: group[group.length - 1]!, ids: group.map((card) => card.id) }));
}

/** The battlefield background: a drag-box selects, a plain click clears. */
function Battlefield({ children }: { children: ReactNode }) {
  const { select } = usePlay();
  const field = useRef<HTMLDivElement>(null);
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
      if (card && card.right > left && card.left < right && card.bottom > top && card.top < bottom) ids.push(...decodeHandles(slot.dataset.playIds));
    }
    select(ids, s.additive ? 'add' : 'replace');
  }
  return <div ref={field} className={styles.field} role="group" aria-label="Battlefield"
    onPointerDown={down} onPointerMove={move} onPointerUp={up}
    onPointerCancel={() => { start.current = null; setBox(null); }}>
    {children}
    {box && <span className={styles.box} style={box} aria-hidden="true" />}
  </div>;
}

/** An ordered drop target whose direct children are card slots. */
function useDrop(place: Omit<PlayPlace, 'before'>, ordered: boolean) {
  const { adapter, dragging } = usePlay();
  const ref = useRef<HTMLDivElement>(null);
  const [caret, setCaret] = useState<{ before: string | null; x: number } | null>(null);
  useEffect(() => { if (!dragging) setCaret(null); }, [dragging]);
  const allowed = (ids: readonly string[]) => adapter.canDrop?.(ids, { ...place, before: null }) ?? true;
  function locate(e: DragEvent<HTMLDivElement>) {
    const area = ref.current!, frame = area.getBoundingClientRect();
    const slots = Array.from(area.querySelectorAll<HTMLElement>(':scope > [data-play-slot]'));
    for (const slot of slots) {
      const box = slot.getBoundingClientRect();
      if (e.clientX < box.left + box.width / 2) return { before: slot.dataset.playFirst ?? null, x: box.left - frame.left };
    }
    const last = slots.at(-1)?.getBoundingClientRect();
    return { before: null, x: last ? last.right - frame.left + 4 : 12 };
  }
  const handlers = {
    onDragOver(e: DragEvent<HTMLDivElement>) {
      if (!carriesPlay(e.dataTransfer) || (dragging && !allowed(dragging))) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = 'move';
      const next = ordered ? locate(e) : { before: null, x: -1 };
      setCaret((prev) => prev && prev.before === next.before && prev.x === next.x ? prev : next);
    },
    onDragLeave(e: DragEvent<HTMLDivElement>) {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setCaret(null);
    },
    onDrop(e: DragEvent<HTMLDivElement>) {
      const at = caret;
      setCaret(null);
      const ids = readDrag(e.dataTransfer);
      if (!ids.length || !allowed(ids)) return;
      e.preventDefault();
      e.stopPropagation();
      adapter.move(ids, { ...place, before: ordered ? at?.before ?? null : null });
    },
  };
  const marker = caret && ordered ? <span className={styles.caret} style={{ insetInlineStart: caret.x - 3 }} aria-hidden="true" /> : null;
  return { ref, handlers, target: caret !== null, marker };
}

function LaneView({ lane, zone = 'battlefield', stack = false }: { lane: PlayLane; zone?: string; stack?: boolean }) {
  const drop = useDrop(stack ? { zone } : { zone, lane: lane.id }, true);
  const groups = groupCards(lane.cards);
  return <div ref={drop.ref} className={styles.lane} role="group" aria-label={lane.label} data-target={drop.target || undefined}
    data-stack={stack || undefined} data-empty={lane.cards.length === 0 || undefined}
    style={{ '--game-grow': groups.length + 1 } as CSSProperties} {...drop.handlers}>
    {groups.map(({ card, ids }) => <PlayCardView key={ids[0]} card={card} zone={zone} group={ids} />)}
    {drop.marker}
  </div>;
}

function HandView({ hand }: { hand: PlayZone }) {
  const drop = useDrop({ zone: hand.id }, true);
  return <div ref={drop.ref} className={styles.hand} role="group" aria-label={`${hand.label}, ${hand.cards.length} cards`}
    data-target={drop.target || undefined} {...drop.handlers}>
    {hand.cards.map((card) => <PlayCardView key={card.id} card={card} zone={hand.id} size="hand" />)}
    {drop.marker}
  </div>;
}

function PileView({ pile }: { pile: PlayPile }) {
  const play = usePlay();
  const drop = useDrop({ zone: pile.id }, false);
  const top = pile.top;
  const text = play.settings.textCards || !top?.face.image;
  return <div ref={drop.ref} className={styles.pile} data-target={drop.target || undefined} {...drop.handlers}>
    <button type="button" className={styles.pileCard} data-empty={pile.count === 0 || undefined} data-play-id={top?.id}
      aria-label={`${pile.label}, ${pile.count} ${pile.count === 1 ? 'card' : 'cards'}${top ? `, top card ${top.face.name}` : ''}. Open`}
      disabled={!play.adapter.openPile}
      draggable={Boolean(pile.dragId)}
      onClick={() => { play.hover(null, null); play.adapter.openPile?.(pile.id); }}
      onContextMenu={(e) => { e.preventDefault(); play.hover(null, null); play.adapter.openPile?.(pile.id); }}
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
      {top ? <PlayFaceView face={top.face} textOnly={text} />
        : pile.count > 0 ? <span className={styles.back} aria-hidden="true" /> : null}
    </button>
    <span className={styles.pileLabel} aria-hidden="true">{pile.label}<span className={styles.pileCount}>{pile.count}</span></span>
  </div>;
}
