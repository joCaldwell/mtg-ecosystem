import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drop.tsx';
import { decodeHandles, type PlayCard, type PlayStackTarget, type PlayZone } from './play-model.ts';
import { ART_RETRY_MS, PlayCardView, PlayFaceView } from './PlayCard.tsx';
import { PlayEffectArt } from './PlayEffects.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { FIT } from './play-fit.ts';
import { chipSpan, grow, LANE, riseAt, RING, TAG_DROP, toBox, toSeat, toStackObject, type Box } from './play-arrows.ts';
import styles from './PlayStack.module.css';

/** From this many objects, neighbouring rows with equal `run` keys fold into one. */
const FOLD_AT = 12;
/** The section's share of the drawer before its rows shrink to names only. */
const SECTION_SHARE = .7;
const ROW_PX = 38, ROW_GAP = 4;

/** Objects about to go on the stack together, such as the viewer's
 * simultaneous triggers (CR 603.3b), in the order they will sit: the first
 * resolves first. The host maps the shown order to its answer. */
export interface PlayStackOrder {
  readonly cards: readonly PlayCard[];
  readonly onChange: (ids: readonly string[]) => void;
}

/** One seat's pass dot in the live stack header, in priority order. */
export interface PlayStackDot {
  readonly seat: string;
  readonly name: string;
  /** Seat colour, as PlayStackInfo.tone. */
  readonly tone: number;
  /** Passed in succession since the last change (the host's `passed`). */
  readonly passed: boolean;
  /** Holds priority now. */
  readonly holding: boolean;
  /** Its pass was the host's, on an object the player never saw: it flashes. */
  readonly hosted?: boolean;
}

interface Row { readonly card: PlayCard; readonly ids: readonly string[] }

const OUTCOME_WORDS = { countered: 'Countered', fizzled: 'Fizzled' } as const;

/** Neighbouring rows with the same run key, at 12+ objects, as one row. */
function foldRows(cards: readonly PlayCard[], fold: boolean): readonly Row[] {
  const rows: { card: PlayCard; ids: string[] }[] = [];
  for (const card of cards) {
    const last = rows.at(-1), run = card.onStack?.run;
    if (fold && last && run && last.card.onStack?.run === run) last.ids.push(card.id);
    else rows.push({ card, ids: [card.id] });
  }
  return rows;
}

function seatStyle(tone: number | undefined): CSSProperties {
  return { '--game-seat': `var(--game-seat-${tone ?? 0})` } as CSSProperties;
}

function targetText(targets: readonly PlayStackTarget[] | undefined): string | null {
  return targets?.length ? `→ ${targets.map((t) => t.share ? `${t.label} (${t.share})` : t.label).join(', ')}` : null;
}

/** A row's second line: targets, then modes, X and costs (their mana as
 * symbols; a target may be a player's own name, so stays text); else its type. */
function subline(card: PlayCard): ReactNode {
  const info = card.onStack, targets = targetText(info?.targets), lines = info?.lines ?? [];
  if (!targets && !lines.length) return card.face.typeLine ?? '';
  return <>{targets}{targets && lines.length ? ' · ' : ''}<PlayManaText text={lines.join(' · ')} /></>;
}

/** The stack, top first, pinned at the top of the side drawer: the top
 * object as a banner of its art with its facts under it (with no art, its
 * face as a card with its facts beside it), then 38px rows. At 12+ objects
 * runs fold into one row; past about 70% of the drawer the rows show names
 * only. The top never scrolls away.
 * Objects the viewer orders (`order`) sit above it, dashed, from "Resolves
 * first" to "Resolves last". ↑↓ walk the objects; Enter opens one's menu. */
export function PlayStack({ zone, order, action, dots, onPoint, id }: {
  zone: PlayZone;
  /** The section's element id, for a control that opens it. */
  id?: string | undefined;
  order?: PlayStackOrder | null | undefined;
  /** A control in the header, such as the playtester's "Resolve top". */
  action?: ReactNode;
  /** The live table's pass dots; the playtester has none. */
  dots?: readonly PlayStackDot[] | null | undefined;
  /** The object pointed at or focused, for its target arrows. */
  onPoint: (id: string | null) => void;
}) {
  // A card dropped on the section goes on the stack, where the host allows it.
  const drop = useDrop({ zone: zone.id }, false);
  const section = drop.ref;
  const cards = [...zone.cards].reverse();
  const top = cards[0];
  const rows = foldRows(cards.slice(1), cards.length >= FOLD_AT);
  // Art that fails to load, asked again, gives the top back its card face;
  // so does choosing text cards.
  const play = usePlay();
  const [broken, setBroken] = useState<ReadonlySet<string>>(() => new Set());
  const art = !play.settings.textCards && top?.face.art && !broken.has(top.face.art) ? top.face.art : null;
  // Names only once full rows would push the section past its share.
  const [room, setRoom] = useState(Infinity);
  useLayoutEffect(() => {
    const element = section.current, drawer = element?.parentElement;
    if (!element || !drawer) return;
    const measure = () => {
      const fixed = [...element.children].filter((child) => !(child as HTMLElement).hasAttribute('data-stack-rows'))
        .reduce((sum, child) => sum + child.getBoundingClientRect().height, 0);
      setRoom(drawer.clientHeight * SECTION_SHARE - fixed);
    };
    measure();
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(measure) : null;
    observer?.observe(drawer);
    return () => observer?.disconnect();
  }, [top?.id, Boolean(order), art]);
  const compact = rows.length * (ROW_PX + ROW_GAP) > room;
  const all = [...(order?.cards ?? []), ...cards];
  useFlip(section, all.map((card) => card.id).join(' '), (id) => all.find((card) => card.id === id)?.onStack?.source ?? null, top?.id);
  function keyDown(e: KeyboardEvent<HTMLElement>) {
    if (e.defaultPrevented || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    const items = [...e.currentTarget.querySelectorAll<HTMLElement>('[data-play-card]')];
    const at = items.indexOf(e.target as HTMLElement);
    if (at < 0) return;
    e.preventDefault();
    items[at + (e.key === 'ArrowUp' ? -1 : 1)]?.focus();
  }
  const point = (e: { target: EventTarget }) => onPoint((e.target as HTMLElement).closest<HTMLElement>('[data-play-card]')?.dataset.playId ?? null);
  const count = cards.length;
  return <div ref={section} id={id} role="region" className={styles.stack} {...drop.state} {...drop.handlers} aria-label={`Stack, ${count} ${count === 1 ? 'object' : 'objects'}`} data-play-stack=""
    onKeyDown={keyDown} onPointerOver={point} onFocus={point} onPointerLeave={() => onPoint(null)} onBlur={() => onPoint(null)}>
    <header className={styles.head}>
      <h2 className={styles.title}>Stack <span className={styles.count}>{count}</span></h2>
      {dots && dots.length > 0 && <span className={styles.dots} role="img"
        aria-label={`Passed: ${dots.filter((d) => d.passed).map((d) => d.name).join(', ') || 'nobody'}`}>
        {dots.map((d) => <i key={d.seat} className={styles.pass} style={seatStyle(d.tone)} title={d.hosted ? `${d.name} (passed by the host)` : d.name}
          data-passed={d.passed || undefined} data-holding={d.holding || undefined} data-hosted={d.hosted || undefined} />)}
      </span>}
      {action}
    </header>
    {order && order.cards.length > 0 && <OrderList order={order} />}
    {top && <div className={styles.top} style={seatStyle(top.onStack?.tone)} data-banner={art ? '' : undefined}>
      <span className={styles.edge} aria-hidden="true" />
      <span className={styles.topCard}>
        <PlayCardView card={top} zone={zone.id} size={art ? 'banner' : 'stack'}
          body={art ? <Banner key={art} card={top} art={art} onError={() => setBroken((set) => new Set(set).add(art))} />
            : top.onStack?.ability ? <PlayFaceView face={top.face} textOnly /> : undefined} />
        {top.onStack?.outcome && <span className={styles.tag} data-outcome={top.onStack.outcome} role="status">{OUTCOME_WORDS[top.onStack.outcome]}</span>}
      </span>
      <TopFacts card={top} banner={!!art} />
    </div>}
    {rows.length > 0 && <div className={styles.rows} data-stack-rows="" data-compact={compact || undefined}>
      {rows.map(({ card, ids }) => <PlayCardView key={card.id} card={card} zone={zone.id} size="row" group={ids}
        body={<RowBody card={card} count={ids.length} />} />)}
    </div>}
  </div>;
}

/** The name the stack shows: the host's, else the face's. */
const stackName = (card: PlayCard) => card.onStack?.name ?? card.face.name;

/** The top object's facts: its text under a banner (a card face shows its
 * own), targets (a gone one struck through, an illegal one marked ⊘), then
 * modes, X and costs. The banner or face names it, the seat edge is its
 * controller and the preview has the full card. */
function TopFacts({ card, banner }: { card: PlayCard; banner: boolean }) {
  const info = card.onStack;
  return <div className={styles.facts}>
    {banner && card.face.text && <span className={styles.text}>{card.face.text}</span>}
    {info?.targets?.map((target, i) => <span key={i} className={styles.target} data-gone={target.gone || undefined} data-illegal={target.legal === false || undefined}>
      {target.gone || target.legal === false ? <span aria-hidden="true">⊘ </span> : '→ '}<span className={styles.targetName}>{target.label}</span>
      {target.share && <b className={styles.share} title={`${target.share} to ${target.label}`}>{target.share}</b>}
      {target.gone && <span className={styles.hidden}> (gone)</span>}
    </span>)}
    {info?.lines?.map((line, i) => <span key={i} className={styles.line}><PlayManaText text={line} /></span>)}
    {info?.casting && <span className={styles.line}>{info.casting}</span>}
  </div>;
}

/** An image's load attempt and its error handler: a refused image is asked
 * for again after ART_RETRY_MS, then `onFail`. Key the image by `attempt`. */
function useRetry(onFail: () => void) {
  const [attempt, setAttempt] = useState(0);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const error = () => {
    const delay = ART_RETRY_MS[attempt];
    if (delay === undefined) onFail();
    else timer.current = setTimeout(() => setAttempt((n) => n + 1), delay);
  };
  return { attempt, error };
}

/** The top object's art crop, its kind and name on a frosted band. */
function Banner({ card, art, onError }: { card: PlayCard; art: string; onError: () => void }) {
  const retry = useRetry(onError);
  return <span className={styles.banner}>
    <img key={retry.attempt} className={styles.bannerArt} src={art} alt="" decoding="async" draggable={false} onError={retry.error} />
    <span className={styles.band}>
      {card.face.typeLine && <span className={styles.bandKind}>{card.face.typeLine}</span>}
      <b className={styles.bandName}>{stackName(card)}</b>
    </span>
  </span>;
}

function RowBody({ card, count }: { card: PlayCard; count: number }) {
  const ability = card.onStack?.ability;
  // A crop that fails to load, asked again, gives the row back the face's image.
  const play = usePlay();
  const [failed, setFailed] = useState(false);
  const retry = useRetry(() => setFailed(true));
  const art = failed || play.settings.textCards ? null : card.face.art;
  const copy = card.onStack?.copy;
  const name = `${stackName(card)}${count > 1 ? ` · ${copy ? 'copy ' : ''}×${count}` : copy ? ' · copy' : ''}`;
  return <span className={styles.row} style={seatStyle(card.onStack?.tone)}>
    <span className={styles.edge} aria-hidden="true" />
    <PlayEffectArt key={art ? retry.attempt : 'face'} image={art ?? card.face.image} onError={art ? retry.error : undefined}
      className={`${styles.thumb}${ability ? ` ${styles.round}` : ''}${art ? ` ${styles.crop}` : ''}`} />
    <span className={styles.rowText}>
      <span className={styles.rowName}>{name}</span>
      <span className={styles.rowSub}>{subline(card)}</span>
    </span>
  </span>;
}

/** The objects being ordered, dashed, first to resolve on top. A row moves
 * by dragging it, or with ↑↓ while focused. */
function OrderList({ order }: { order: PlayStackOrder }) {
  const play = usePlay();
  const list = useRef<HTMLOListElement>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const ids = order.cards.map((card) => card.id);
  const refocus = useRef<string | null>(null);
  useLayoutEffect(() => {
    const id = refocus.current;
    refocus.current = null;
    if (id) list.current?.querySelector<HTMLElement>(`[data-order-id="${CSS.escape(id)}"]`)?.focus();
  });
  const move = (id: string, to: number) => {
    const from = ids.indexOf(id);
    if (from < 0 || to < 0 || to >= ids.length || to === from) return false;
    const next = ids.filter((other) => other !== id);
    next.splice(to, 0, id);
    order.onChange(next);
    return true;
  };
  const moveRef = useRef(move);
  moveRef.current = move;
  // The document follows a drag: a moved row is re-inserted, which drops any
  // pointer capture, and a release outside the list still ends it.
  useEffect(() => {
    const owner = list.current?.ownerDocument;
    if (!dragging || !owner) return;
    const follow = (e: MouseEvent) => {
      if (!(e.buttons & 1)) { setDragging(null); return; }
      if (!list.current) return;
      // Its place: how many other rows' middles lie above the pointer.
      const others = [...list.current.querySelectorAll<HTMLElement>('[data-order-id]')].filter((row) => row.dataset.orderId !== dragging);
      moveRef.current(dragging, others.filter((row) => { const box = row.getBoundingClientRect(); return box.top + box.height / 2 < e.clientY; }).length);
    };
    const end = () => setDragging(null);
    owner.addEventListener('pointermove', follow);
    owner.addEventListener('pointerup', end);
    owner.addEventListener('pointercancel', end);
    return () => { owner.removeEventListener('pointermove', follow); owner.removeEventListener('pointerup', end); owner.removeEventListener('pointercancel', end); };
  }, [dragging]);
  function pointerDown(e: PointerEvent<HTMLElement>, id: string) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.focus();
    setDragging(id);
  }
  function keyDown(e: KeyboardEvent<HTMLElement>, id: string, at: number) {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    if (move(id, at + (e.key === 'ArrowUp' ? -1 : 1))) refocus.current = id;
  }
  return <div className={styles.order}>
    <span className={styles.edgeLabel}>Resolves first</span>
    <ol ref={list} className={styles.orderList} aria-label="Order: first resolves first. Drag, or press ↑ or ↓, to move one.">
      {order.cards.map((card, i) => <li key={card.id} className={styles.orderRow} data-order-id={card.id} data-play-id={card.id}
        data-dragging={dragging === card.id || undefined} tabIndex={0}
        aria-label={`${card.face.name}, ${i + 1} of ${ids.length}`}
        onPointerDown={(e) => pointerDown(e, card.id)}
        onPointerEnter={(e) => play.hover(card, e.currentTarget)} onPointerLeave={() => play.hover(null, null)}
        onFocus={(e) => play.hover(card, e.currentTarget)} onBlur={() => play.hover(null, null)}
        onKeyDown={(e) => keyDown(e, card.id, i)}>
        <RowBody card={card} count={1} />
      </li>)}
    </ol>
    <span className={styles.edgeLabel}>Resolves last</span>
  </div>;
}

/** Rows glide to their new places; a new object slides in, from its source
 * on the board when that is in view, the section's first top too (`lead`).
 * Nothing moves with reduced motion. */
function useFlip(scope: RefObject<HTMLElement | null>, order: string, sourceOf: (id: string) => string | null, lead: string | undefined) {
  const committed = useRef<string | null>(null);
  const before = useRef<Map<string, DOMRect> | null>(null);
  if (order !== committed.current && scope.current && !before.current) before.current = rects(scope.current);
  useLayoutEffect(() => {
    const from = before.current, element = scope.current, first = committed.current === null;
    committed.current = order;
    before.current = null;
    if ((!first && !from) || !element || typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const table = element.closest('[data-play-table]');
    for (const [id, item] of items(element)) {
      if (first && id !== lead) continue;
      const now = item.getBoundingClientRect(), was = from?.get(id);
      if (was) {
        const dx = was.left - now.left, dy = was.top - now.top;
        // A row that becomes the top grows into its slot.
        const sx = was.width / Math.max(1, now.width), sy = was.height / Math.max(1, now.height);
        const grows = Math.abs(sx - 1) > .05 || Math.abs(sy - 1) > .05;
        if (grows) item.animate?.([{ transform: `translate(${dx}px, ${dy}px) scale(${sx}, ${sy})`, transformOrigin: 'top left' }, { transform: 'none', transformOrigin: 'top left' }], { duration: 220, easing: 'cubic-bezier(.2, .7, .3, 1)' });
        else if (Math.abs(dy) > .5) item.animate?.([{ transform: `translateY(${dy}px)` }, { transform: 'none' }], { duration: 180, easing: 'ease-out' });
        continue;
      }
      // New: from its source on the board, else down from above.
      const source = sourceOf(id);
      const layout = table?.querySelector('[data-play-layout]');
      const start = source && layout ? boardBox(layout, source) ?? undefined : undefined;
      const frames = start && start.width > 0
        ? [{ transform: `translate(${start.left - now.left}px, ${start.top - now.top}px) scale(${start.width / Math.max(1, now.width)})`, transformOrigin: 'top left', opacity: .6 },
          { transform: 'none', transformOrigin: 'top left', opacity: 1 }]
        : [{ transform: 'translateY(-.75rem)', opacity: 0 }, { transform: 'none', opacity: 1 }];
      item.animate?.(frames, { duration: start ? 320 : 200, easing: 'cubic-bezier(.2, .7, .3, 1)' });
    }
  });
}

/** Where a card shows on the board: its own card, or the grouped slot it
 * is one of (a slot shows only its first card). Null when not in view. */
function boardBox(layout: ParentNode, id: string): DOMRect | null {
  // An open zone panel's card, while scrolled into its grid's view, before
  // a pile's top card that names it too.
  const handle = `[data-play-id="${CSS.escape(id)}"]`;
  const inPanel = layout.querySelector<HTMLElement>(`[data-play-overlay] ${handle}`);
  const panel = inPanel?.getBoundingClientRect(), view = inPanel?.closest('ol')?.getBoundingClientRect();
  if (panel && panel.width > 0 && (!view || (panel.bottom > view.top + 8 && panel.top < view.bottom - 8))) return panel;
  let element = layout.querySelector<HTMLElement>(`${handle}:not([data-play-overlay] *)`);
  if (!element) {
    const slot = [...layout.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]')].find((s) => decodeHandles(s.dataset.playIds).includes(id));
    element = slot?.querySelector<HTMLElement>('[data-play-card]') ?? slot ?? null;
  }
  const box = element?.getBoundingClientRect();
  return box && box.width > 0 ? box : null;
}

function items(scope: HTMLElement): Map<string, HTMLElement> {
  const found = new Map<string, HTMLElement>();
  for (const item of scope.querySelectorAll<HTMLElement>('[data-play-slot], [data-order-id]')) {
    const id = item.dataset.playFirst ?? item.dataset.orderId;
    if (id) found.set(id, item);
  }
  return found;
}

function rects(scope: HTMLElement): Map<string, DOMRect> {
  return new Map([...items(scope)].map(([id, item]) => [id, item.getBoundingClientRect()]));
}

/** Arrows from the top object, and from the one pointed at, to what they
 * target, in the controller's colour over a dark halo, each ending in a head
 * at the centre of the target's facing edge (play-arrows.ts). A card on the
 * shown board, in an open zone panel or in a rail pile gets a ring; a player,
 * a ring round their seat chip; a card on a board not shown, a tag with its
 * name hung under its seat's chip; another
 * stack object, a bracket along the drawer's edge. Chip arrows run in the gap
 * under the chip band, never across chip text; a chip under the drawer gets
 * none. A gone or illegal target's arrow is
 * dashed. A new arrow draws in, then its head and tag settle. */
export function PlayStackArrows({ table, cards, pointed }: {
  table: RefObject<HTMLElement | null>;
  /** The stack, bottom first, as PlayTableModel.stack. */
  cards: readonly PlayCard[];
  pointed: string | null;
}) {
  const [marks, setMarks] = useState<readonly Mark[]>([]);
  const shown = [...new Set([cards.at(-1)?.id, pointed].filter((id): id is string => !!id))]
    .flatMap((id) => cards.find((card) => card.id === id) ?? []);
  const key = JSON.stringify(shown.map((card) => [card.id, card.onStack?.tone, card.onStack?.targets]));
  useEffect(() => {
    const root = table.current;
    if (!root) return;
    let frame = 0;
    const measure = () => setMarks((prev) => {
      const next = arrowMarks(root, shown);
      return JSON.stringify(next) === JSON.stringify(prev) ? prev : next;
    });
    // Rows glide for a moment after a change: follow them.
    const until = performance.now() + 400;
    const follow = () => { measure(); if (performance.now() < until) frame = requestAnimationFrame(follow); };
    follow();
    // The board changes under it (another seat shown, cards refit, a prompt
    // band): measure again on the next frame. Its own arrows are ignored.
    let queued = 0;
    const later = (changes?: MutationRecord[]) => {
      if (changes && changes.every((change) => (change.target as Element).closest?.('[data-play-arrows]'))) return;
      if (!queued) queued = requestAnimationFrame(() => { queued = 0; measure(); });
    };
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(() => later()) : null;
    observer?.observe(root);
    const layout = root.querySelector('[data-play-layout]');
    if (layout) observer?.observe(layout);
    const mutations = typeof MutationObserver === 'function' ? new MutationObserver(later) : null;
    mutations?.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'data-play-ids', 'data-size'] });
    root.addEventListener('scroll', measure, true);
    return () => { cancelAnimationFrame(frame); cancelAnimationFrame(queued); observer?.disconnect(); mutations?.disconnect(); root.removeEventListener('scroll', measure, true); };
  }, [key, table]);
  if (!marks.length) return null;
  return <div className={styles.arrows} aria-hidden="true" data-play-arrows="">
    <svg>
      {marks.map((mark) => <g key={mark.key} style={seatStyle(mark.tone)} data-gone={mark.gone || undefined} data-illegal={mark.illegal || undefined}>
        {mark.ring && <rect className={`${styles.halo} ${styles.settle}`} {...mark.ring} rx={8} />}
        {mark.ring && <rect className={`${styles.ring} ${styles.settle}`} {...mark.ring} rx={8} />}
        {/* A solid line draws in along its length (pathLength 1); a dashed one keeps its dash in pixels. */}
        <path className={`${styles.halo} ${styles.draw}`} d={mark.path} pathLength={mark.gone || mark.illegal ? undefined : 1} />
        <path className={`${styles.line} ${styles.draw}`} d={mark.path} pathLength={mark.gone || mark.illegal ? undefined : 1} />
        <path className={`${styles.head} ${styles.settle}`} d={mark.head} />
      </g>)}
    </svg>
    {marks.flatMap((mark) => mark.tag ? [<span key={mark.key} className={`${styles.cardTag} ${styles.settle}`} style={{ ...seatStyle(mark.tone), left: mark.tag.x, top: mark.tag.y }}
      data-illegal={mark.tag.illegal || undefined}><span>{mark.tag.label}</span></span>] : [])}
    {marks.flatMap((mark) => mark.share ? [<span key={`${mark.key}:share`} className={`${styles.share} ${styles.onRing} ${styles.settle}`}
      style={{ ...seatStyle(mark.tone), left: mark.share.x, top: mark.share.y }}>{mark.share.text}</span>] : [])}
  </div>;
}

interface Mark {
  /** The stack object and the target's index: a new target draws in. */
  readonly key: string;
  readonly tone: number;
  readonly path: string;
  readonly head: string;
  readonly ring?: Box | undefined;
  /** A card on a board not shown: its name, right edge at x, centred on y;
   * dashed when any target it names is illegal. */
  readonly tag?: { readonly x: number; readonly y: number; readonly label: string; readonly illegal: boolean } | undefined;
  /** A divided amount's share, on the ring's corner. */
  readonly share?: { readonly x: number; readonly y: number; readonly text: string } | undefined;
  readonly gone?: boolean | undefined;
  /** Present but no longer legal: dashed, its ring dashed too. */
  readonly illegal?: boolean | undefined;
}

function arrowMarks(root: HTMLElement, cards: readonly PlayCard[]): Mark[] {
  const frame = root.getBoundingClientRect();
  const stack = root.querySelector<HTMLElement>('[data-play-stack]');
  if (!stack) return [];
  const find = (scope: ParentNode, id: string) => {
    const element = scope.querySelector<HTMLElement>(`[data-play-id="${CSS.escape(id)}"]`);
    const box = element?.getBoundingClientRect();
    return box && box.width > 0 ? box : null;
  };
  const local = (box: DOMRect): Box => ({ x: box.left - frame.left, y: box.top - frame.top, width: box.width, height: box.height });
  const layout = root.querySelector('[data-play-layout]') ?? root;
  const marks: Mark[] = [];
  // The chip band's boxes; chip routes run under its lowest chip.
  const chips = [...root.querySelectorAll<HTMLElement>('[data-play-seat]')].map((c) => local(c.getBoundingClientRect())).filter((c) => c.width > 0);
  const lane = Math.max(...chips.map((c) => c.y + c.height)) + LANE;
  // Off-board cards on one seat share one tag.
  const tags = new Map<string, { drop: number; x: number; y: number; label: string; illegal: boolean }>();
  const rail = root.querySelector('[data-play-rail]')?.getBoundingClientRect(), drawer = stack.closest('aside')?.getBoundingClientRect();
  for (const card of cards) {
    const from = find(stack, card.id);
    if (!from) continue;
    const start = { x: from.left - frame.left, y: from.top + Math.min(from.height / 2, 40) - frame.top };
    const tone = card.onStack?.tone ?? 0;
    for (const [i, target] of (card.onStack?.targets ?? []).entries()) {
      const base = { key: `${card.id}>${i}`, tone, gone: target.gone, illegal: target.legal === false };
      const share = (ring: Box) => target.share ? { share: { x: ring.x + ring.width, y: ring.y, text: target.share } } : {};
      const onStack = target.stack ? find(stack, target.stack) : null;
      if (onStack) {
        marks.push({ ...base, ...toStackObject(start, local(onStack)) });
        continue;
      }
      // A card in a closed pile of the rail: the arrow ends on the pile,
      // unless a narrow window's stack drawer lies over it (then its tag).
      let onBoard = target.card ? boardBox(layout, target.card)
        ?? (target.pile ? root.querySelector(`[data-play-pile="${CSS.escape(target.pile)}"] > button`)?.getBoundingClientRect() ?? null : null) : null;
      if (onBoard && rail && drawer && onBoard.left >= rail.left - 1 && onBoard.right > drawer.left && onBoard.left < drawer.right
        && onBoard.bottom > drawer.top && onBoard.top < drawer.bottom) onBoard = null;
      if (onBoard) {
        const ring = grow(local(onBoard), RING);
        marks.push({ ...base, ...toBox(start, ring), ring: target.gone ? undefined : ring, ...share(ring) });
        continue;
      }
      const element = target.seat ? root.querySelector<HTMLElement>(`[data-play-seat="${CSS.escape(target.seat)}"]`) : null;
      const box = element?.getBoundingClientRect();
      const chip = box && box.width > 0 ? chipSpan(start, local(box)) : null;
      if (!chip) continue;
      // Chips of lower rows, when the band wraps: the route threads a gap between them.
      const below = chips.filter((c) => c.y >= chip.y + chip.height);
      if (!target.card) {
        const route = toSeat(start, chip, lane, riseAt(chip, below));
        if (route) marks.push({ ...base, ...route, ring: target.gone ? undefined : grow(chip, RING), ...share(grow(chip, RING)) });
        continue;
      }
      // A card on a board not shown: a tag with its name hung under the lane,
      // its right end under the end of the chip's head (a lone seat in a
      // wrapped row spans the band). Under a lower row it also names the seat.
      const shared = tags.get(target.seat!);
      const x = shared?.drop ?? chip.x + Math.min(chip.width, 1.25 * FIT.seatFloor) - 22;
      const route = toSeat(start, chip, lane, x, true);
      if (!route) continue;
      const named = target.share ? `${target.label} (${target.share})` : target.label;
      const label = below.length ? `${element!.getAttribute('aria-label')} · ${named}` : named;
      if (shared) {
        if (!shared.label.split(', ').includes(label)) shared.label += `, ${label}`;
        shared.illegal ||= base.illegal;
      } else tags.set(target.seat!, { drop: x, x: x + 12, y: lane + TAG_DROP + 9, label, illegal: base.illegal });
      marks.push({ ...base, ...route, ...(shared ? {} : { tag: tags.get(target.seat!) }) });
    }
  }
  return marks;
}

/** Whether the stack holds the side drawer open: from an object arriving on
 * an empty stack until `turn` changes or `release` (the player closed it),
 * so the board reflows at most once a turn, never per spell. */
export function useStackHold(busy: boolean, turn: unknown): readonly [boolean, () => void] {
  const [hold, setHold] = useState({ turn, busy, held: busy, released: false });
  let next = hold;
  // A release lasts the turn: the next spell this turn does not reopen it.
  if (turn !== next.turn) next = { turn, busy, held: busy, released: false };
  if (busy !== next.busy) next = { ...next, busy, held: !next.released && (next.held || busy) };
  if (next !== hold) setHold(next);
  return [next.held, () => setHold((h) => ({ ...h, held: false, released: true }))] as const;
}

/** The stack on a table narrower than FIT.seatEndUntil: a FIT.seatEnd slot
 * at the end of the band's first row, kept whether or not anything is on
 * the stack, naming the count and the top object (else the first the viewer
 * orders). Pressing it opens the full stack (`PlayStack`) over the table and
 * closes it again; empty, it rests quiet. It never opens by itself, so a
 * choice answered in the stack (triggers to order, a candidate on it) marks
 * it instead. A card dropped on it goes on the stack, where the host allows it. */
export function PlayStackPeek({ zone, order, busy, open, list, button, onToggle }: {
  zone: PlayZone;
  order?: PlayStackOrder | null | undefined;
  busy: boolean;
  open: boolean;
  /** The open stack's id, for aria-controls. */
  list: string;
  button: RefObject<HTMLButtonElement | null>;
  onToggle: (keyboard: boolean) => void;
}) {
  const drop = useDrop({ zone: zone.id }, false);
  const play = usePlay();
  const top = zone.cards.at(-1) ?? order?.cards[0];
  const name = top ? `${stackName(top)}${top.onStack?.copy ? ' · copy' : ''}` : null;
  const count = zone.cards.length + (order?.cards.length ?? 0);
  const wants = Boolean(order?.cards.length) || zone.cards.some((card) => { const offer = play.adapter.candidate?.(card.id); return offer && !offer.quiet; });
  return <div ref={drop.ref} className={styles.peek} {...drop.state} {...drop.handlers} data-play-peek="" data-open={open || undefined} data-wants={wants || undefined}>
    <button ref={button} type="button" className={styles.peekButton} disabled={!busy} aria-expanded={busy ? open : undefined}
      aria-controls={open ? list : undefined} aria-label={busy ? `Stack, ${count} ${count === 1 ? 'object' : 'objects'}${name ? `: ${name} on top` : ''}${wants ? ', choice waiting' : ''}` : 'Stack, empty'}
      title={name ?? undefined} onClick={(e) => onToggle(e.detail === 0)}>
      <span className={styles.peekHead} aria-hidden="true">
        Stack{busy && <span className={styles.peekCount}>{count}</span>}
        {busy && <svg className={styles.peekCaret} viewBox="0 0 12 12"><path d="M2.5 4.5 6 8l3.5-3.5" /></svg>}
      </span>
      <span className={styles.peekName} aria-hidden="true" data-peek-top={top?.id}>{name ?? 'Empty'}</span>
    </button>
  </div>;
}

/** A host's departure beat for object `id` while the stack only peeks
 * (PlayStackPeek, list closed): over `ms`, the drawer's flight, the name
 * lifts out of the peek's slot and fades, then the next name fades in.
 * Returns the animations (none when the peek does not show `id`, or under
 * reduced motion) so the host can finish them with its beat. */
export function departPeek(root: ParentNode, id: string, ms: number): Animation[] {
  const name = root.querySelector<HTMLElement>(`[data-play-peek] [data-peek-top="${CSS.escape(id)}"]`);
  const slot = name?.closest<HTMLElement>('[data-play-peek]');
  if (!name || !slot || ms < 1 || matchMedia('(prefers-reduced-motion: reduce)').matches) return [];
  const at = slot.getBoundingClientRect(), box = name.getBoundingClientRect();
  const ghost = name.cloneNode(true) as HTMLElement;
  ghost.removeAttribute('data-peek-top');
  ghost.classList.add(styles.peekGhost!);
  Object.assign(ghost.style, { left: `${box.left - at.left}px`, top: `${box.top - at.top}px`, width: `${box.width}px` });
  slot.append(ghost);
  const out = ghost.animate([{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'translateY(-.5rem)', offset: .7 }, { opacity: 0, transform: 'translateY(-.5rem)' }],
    { duration: ms, easing: 'cubic-bezier(.4, 0, .2, 1)', fill: 'forwards' });
  const gone = () => ghost.remove();
  out.addEventListener('finish', gone);
  out.addEventListener('cancel', gone);
  return [out, name.animate([{ opacity: 0 }, { opacity: 0, offset: .7 }, { opacity: 1 }], { duration: ms, easing: 'ease-out' })];
}
