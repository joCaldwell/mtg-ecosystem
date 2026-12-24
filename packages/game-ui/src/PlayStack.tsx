import { Fragment, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import { useDrop } from './play-drag.tsx';
import { decodeHandles } from './play-groups.ts';
import type { PlayCard, PlayStackInfo, PlayStackTarget, PlayZone } from './play-model.ts';
import { PlayCardView } from './PlayCard.tsx';
import { ART_RETRY_MS, PlayFaceView } from './PlayCardFace.tsx';
import { PlayEffectArt } from './PlayEffects.tsx';
import { PlayImg, PlayReference } from './PlayPanel.tsx';
import { PlayArrow } from './PlayArrow.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { fromUnder, grow, LANE, riseAt, RING, toBox, toSeat, toStackObject, type Box, type Route } from './play-arrows.ts';
import styles from './PlayStack.module.css';

/** From this many objects, neighbouring rows with equal `run` keys fold into one. */
export const FOLD_AT = 12;
/** The section's share of the drawer before its rows shrink to names only. */
const SECTION_SHARE = .7;
/** The preview's rounded corner: an arrow starting lower leaves by its bottom edge. */
const CORNER = 14;
/** A row's height, that of one whose line wraps to two, and the gap between rows. */
const ROW_PX = 44, WRAPPED_PX = 76;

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

export interface Row { readonly card: PlayCard; readonly ids: readonly string[] }

const OUTCOME_WORDS = { countered: 'Countered', fizzled: 'Fizzled' } as const;

/** Neighbouring rows with the same run key, at 12+ objects, as one row. */
export function foldRows(cards: readonly PlayCard[], fold: boolean): readonly Row[] {
  const rows: { card: PlayCard; ids: string[] }[] = [];
  for (const card of cards) {
    const last = rows.at(-1), run = card.onStack?.run;
    if (fold && last && run && last.card.onStack?.run === run) last.ids.push(card.id);
    else rows.push({ card, ids: [card.id] });
  }
  return rows;
}

export function seatStyle(tone: number | undefined): CSSProperties {
  return { '--game-seat': `var(--game-seat-${tone ?? 0})` } as CSSProperties;
}

function TargetName({ target }: { target: PlayStackTarget }) {
  const { cards } = usePlay();
  const id = target.stack ?? target.card;
  return <PlayReference card={id && !target.gone ? cards.get(id) : null}>{target.label}</PlayReference>;
}

/** An entry's targets by the chosen mode they belong to, or as one group with no mode. */
function targetGroups(info: PlayStackInfo | undefined): { mode?: string; targets: readonly PlayStackTarget[] }[] {
  const targets = info?.targets ?? [];
  return info?.modes?.map((mode) => ({ mode: mode.text, targets: mode.targets.map((i) => targets[i]!) })) ?? [{ targets }];
}

/** A stack object's line in two parts: `paid`, "Copy" then X and the extra
 * costs paid, or null with none paid; and `rest`, "Copy" when nothing was
 * paid, its targets, each after its mode, then its other modes and facts.
 * `arrow`: `rest` opens on a bare arrow. Mana shows as symbols; a target may
 * be a player's own name, so stays text. */
function stackParts(card: PlayCard): { paid: ReactNode; rest: ReactNode; arrow: boolean } {
  const info = card.onStack, all = info?.lines ?? [];
  const first = info?.paid?.map((i) => all[i]!) ?? [], others = all.filter((_, i) => !info?.paid?.includes(i));
  const groups = info?.targets?.length ? targetGroups(info) : [];
  const copy = (groups.length > 0 || first.length > 0) && others[0] === 'Copy', lines = copy ? others.slice(1) : others;
  const paid = first.length ? <>{copy && 'Copy · '}<PlayManaText text={first.join(' · ')} /></> : null;
  const bare = copy && !paid ? (info?.modes ? 'Copy · ' : 'Copy ') : null;
  const rest = groups.length || lines.length ? <>{bare}
    {groups.map(({ mode, targets }, i) => <Fragment key={i}>
      {i > 0 && ' · '}{mode && <><PlayManaText text={mode} />{' '}</>}
      {targets.map((target, j) => <Fragment key={j}>
        {j ? ', ' : <><PlayArrow />{' '}</>}<TargetName target={target} />{target.share && ` (${target.share})`}
      </Fragment>)}
    </Fragment>)}
    {groups.length && lines.length ? ' · ' : ''}<PlayManaText text={lines.join(' · ')} /></> : null;
  return { paid, rest, arrow: !bare && groups.length > 0 && !info?.modes };
}

/** A stack object's one line, what was paid first so a cut line still says
 * it (a copy says so ahead of that); `led` is what goes before it, with its
 * dot unless an arrow follows. Null when it has none. */
export function stackLine(card: PlayCard, led?: ReactNode): ReactNode {
  const { paid, rest, arrow } = stackParts(card);
  if (!paid && !rest) return null;
  return <>{led && <>{led}{!paid && arrow ? ' ' : ' · '}</>}{paid}{paid && rest && (arrow ? ' ' : ' · ')}{rest}</>;
}

/** A row's second line: its stack line, an ability's led by its kind, as it
 * shares its source's name; else its type. What was paid stands apart from the
 * rest, so a stack row can keep it whole. */
function RowSub({ card }: { card: PlayCard }) {
  const kind = card.onStack?.kind, led = kind === 'trigger' ? 'Trigger' : kind === 'ability' ? 'Ability' : null;
  const { paid, rest, arrow } = stackParts(card);
  if (!paid) return <span className={styles.rowSub}>{stackLine(card, led) ?? card.face.typeLine}</span>;
  return <span className={styles.rowSub} data-paid="">
    <span className={styles.rowPaid}>{led && `${led} · `}{paid}</span>
    {rest && <>{' '}<span className={styles.rowRest}>{!arrow && <span className={styles.rowDot}>· </span>}{rest}</span></>}
  </span>;
}

/** The stack, top first, pinned at the top of the side drawer: the top
 * object as a banner of its art with its facts under it (with no art, its
 * face as a card with its facts beside it), then rows, their line wrapping to
 * two while every row could. At 12+ objects runs fold into one row; past
 * the drawer, or 70% of it over an open panel, the rows show names only. The top never scrolls away.
 * Objects the viewer orders (`order`) sit above it, dashed, from "Resolves
 * first" to "Resolves last". ↑↓ walk the objects; Enter opens one's menu.
 * It stays when the stack empties, and says so. */
export function PlayStack({ zone, order, action, dots, onPoint, id, shares }: {
  zone: PlayZone;
  /** The section's element id, for the button that opens it. */
  id: string;
  order?: PlayStackOrder | null | undefined;
  /** A control in the header, such as the playtester's "Resolve top". */
  action?: ReactNode;
  /** The live table's pass dots; the playtester has none. */
  dots?: readonly PlayStackDot[] | null | undefined;
  /** The object pointed at or focused, for its target arrows. */
  onPoint: (id: string | null) => void;
  /** Log or Effects is open under it. */
  shares: boolean;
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
      // All but the rows: the section's own edges, then each part and the gap after it.
      const style = getComputedStyle(element), px = (value: string) => parseFloat(value) || 0;
      const fixed = [...element.children].filter((child) => !(child as HTMLElement).hasAttribute('data-stack-rows'))
        .reduce((sum, child) => sum + child.getBoundingClientRect().height + px(style.rowGap),
          px(style.paddingTop) + px(style.paddingBottom) + px(style.borderTopWidth) + px(style.borderBottomWidth));
      setRoom(drawer.clientHeight * (shares ? SECTION_SHARE : 1) - fixed);
    };
    measure();
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(measure) : null;
    observer?.observe(drawer);
    return () => observer?.disconnect();
  }, [top?.id, Boolean(order), art, shares]);
  const fits = (height: number) => rows.length * height <= room;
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
  // Triggers being ordered count with the stack, as its button counts them.
  const count = cards.length + (order?.cards.length ?? 0);
  return <div ref={section} id={id} role="region" className={styles.stack} data-shares={shares || undefined} {...drop.state} aria-label={stackLabel(count)} data-play-stack=""
    onKeyDown={keyDown} onPointerOver={point} onFocus={point} onPointerLeave={() => onPoint(null)} onBlur={() => onPoint(null)}>
    <header className={styles.head}>
      <h2 className={styles.title}>Stack{count > 0 && <> <span className={styles.count}>{count}</span></>}</h2>
      {count > 0 && dots && dots.length > 0 && <span className={styles.dots} role="img"
        aria-label={`Passed: ${dots.filter((d) => d.passed).map((d) => d.name).join(', ') || 'nobody'}`}>
        {dots.map((d) => <i key={d.seat} className={styles.pass} style={seatStyle(d.tone)} title={d.hosted ? `${d.name} (passed by the host)` : d.name}
          data-passed={d.passed || undefined} data-holding={d.holding || undefined} data-hosted={d.hosted || undefined} />)}
      </span>}
      {action}
    </header>
    {count === 0 && <p className={styles.empty}>Nothing on the stack</p>}
    {order && order.cards.length > 0 && <OrderList order={order} />}
    {top && <div className={styles.top} style={seatStyle(top.onStack?.tone)} data-banner={art ? '' : undefined}>
      <span className={styles.topCard}>
        <PlayCardView card={top} zone={zone.id} size={art ? 'banner' : 'stack'}
          body={art ? <Banner key={art} card={top} art={art} onError={() => setBroken((set) => new Set(set).add(art))} />
            : top.onStack?.ability ? <PlayFaceView face={top.face} textOnly /> : undefined} />
        {top.onStack?.outcome && <span className={styles.tag} data-outcome={top.onStack.outcome} role="status">{OUTCOME_WORDS[top.onStack.outcome]}</span>}
      </span>
      <TopFacts card={top} banner={!!art} />
    </div>}
    {rows.length > 0 && <div className={styles.rows} data-stack-rows="" data-compact={!fits(ROW_PX) || undefined} data-wraps={fits(WRAPPED_PX) || undefined}>
      {rows.map(({ card, ids }) => <PlayCardView key={card.id} card={card} zone={zone.id} size="row" group={ids}
        body={<RowBody card={card} count={ids.length} />} />)}
    </div>}
  </div>;
}

/** What the stack is called aloud, here and on its button. */
export const stackLabel = (count: number) => count ? `Stack, ${count} ${count === 1 ? 'object' : 'objects'}` : 'Stack, empty';

/** Focus on the stack section open in `scope`: the first trigger being
 * ordered, else its top object, else its close button. False with none open. */
export function focusStack(scope: ParentNode | null | undefined): boolean {
  const stack = scope?.querySelector('[data-play-stack]');
  const at = stack?.querySelector<HTMLElement>('[data-order-id]') ?? stack?.querySelector<HTMLElement>('[data-play-card]') ?? stack?.querySelector<HTMLElement>('button');
  at?.focus({ preventScroll: true });
  return Boolean(at);
}

/** The name the stack shows: the host's, else the face's. */
export const stackName = (card: PlayCard) => card.onStack?.name ?? card.face.name;

/** The top object's facts: its text under a banner (a card face shows its
 * own), targets (a gone one struck through, an illegal one marked ⊘) under
 * the mode each belongs to, then other modes, X and costs. The banner or face names it, the preview has the full card. */
function TopFacts({ card, banner }: { card: PlayCard; banner: boolean }) {
  const info = card.onStack;
  return <div className={styles.facts}>
    {!banner && <span className={styles.identity}>
      <PlayReference card={card}>{stackName(card)}</PlayReference><span className={styles.controller}>{info?.controller}</span>
    </span>}
    {banner && card.face.text && <span className={styles.text}><PlayManaText text={card.face.text} /></span>}
    {targetGroups(info).map(({ mode, targets }, group) => <Fragment key={group}>
      {mode && <span className={styles.line}><PlayManaText text={mode} /></span>}
      {targets.map((target, i) => <span key={i} className={styles.target} data-gone={target.gone || undefined} data-illegal={target.legal === false || undefined}>
        {target.gone || target.legal === false ? <span aria-hidden="true">⊘ </span> : <><PlayArrow />{' '}</>}<span className={styles.targetName}><TargetName target={target} /></span>
        {target.share && <b className={styles.share} title={`${target.share} to ${target.label}`}>{target.share}</b>}
        {target.gone && <span className={styles.hidden}> (gone)</span>}
      </span>)}
    </Fragment>)}
    {info?.lines?.map((line, i) => <span key={i} className={styles.line}><PlayManaText text={line} /></span>)}
    {info?.casting && <span className={styles.line}>{info.casting}</span>}
  </div>;
}

/** An image's load attempt and its error handler: a refused image is asked
 * for again after ART_RETRY_MS, then `onFail`. Key the image by `attempt`. */
export function useRetry(onFail: () => void) {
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
    <PlayImg key={retry.attempt} className={styles.bannerArt} src={art} alt="" decoding="async" draggable={false} onError={retry.error} />
    <span className={styles.band}>
      {card.face.typeLine && <span className={styles.bandKind}>{card.face.typeLine}</span>}
      <span className={styles.identity}>
        <b className={styles.bandName} data-card-reference="">{stackName(card)}</b>
        <span className={styles.controller}>{card.onStack?.controller}</span>
      </span>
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
  const name = count > 1 ? `${stackName(card)} · ${card.onStack?.copy ? 'copy ' : ''}×${count}` : stackName(card);
  return <span className={styles.row} style={seatStyle(card.onStack?.tone)}>
    <PlayEffectArt key={art ? retry.attempt : 'face'} image={art ?? card.face.image} name={card.face.name} onError={art ? retry.error : undefined}
      className={`${styles.thumb}${ability ? ` ${styles.round}` : ''}${art ? ` ${styles.crop}` : ''}`} />
    <span className={styles.rowText}>
      <span className={styles.identity}>
        <span className={styles.rowName} data-card-reference="">{name}</span>
        <span className={styles.controller}>{card.onStack?.controller}</span>
      </span>
      <RowSub card={card} />
    </span>
  </span>;
}

/** An object to order as the stage lists it: its art, name and whole line,
 * `count` alike ones as one row. */
export function StackRow({ card, count }: { readonly card: PlayCard; readonly count: number }) {
  return <span className={styles.stageRow}><RowBody card={card} count={count} /></span>;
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
 * is one of (a slot shows only its first card), never its name in an open
 * list. Null when not in view. */
function boardBox(layout: ParentNode, id: string): DOMRect | null {
  // An open zone panel's card, while scrolled into its grid's view, before
  // a pile's top card that names it too.
  const handle = `[data-play-id="${CSS.escape(id)}"]`;
  const inPanel = layout.querySelector<HTMLElement>(`[data-play-overlay] ${handle}`);
  const panel = inPanel?.getBoundingClientRect(), view = inPanel?.closest('ol')?.getBoundingClientRect();
  if (panel && panel.width > 0 && (!view || (panel.bottom > view.top + 8 && panel.top < view.bottom - 8))) return panel;
  let element = layout.querySelector<HTMLElement>(`${handle}:not([data-play-overlay] *, [data-play-popup] *)`);
  if (!element) {
    const slot = [...layout.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]')].find((s) => decodeHandles(s.dataset.playIds).includes(id));
    element = slot?.querySelector<HTMLElement>('[data-play-card]') ?? slot ?? null;
  }
  const box = element?.getBoundingClientRect();
  // A scrolled-out card must not point into a neighbouring mat.
  const mat = element?.closest('[data-play-mat]')?.getBoundingClientRect();
  if (box && mat && (box.right <= mat.left || box.left >= mat.right || box.bottom <= mat.top || box.top >= mat.bottom)) return null;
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

/** Arrows from the `shown` stack objects, as drawn in `source` (the open
 * stack section or its button's preview), to what they target, in the controller's colour over a dark halo, each ending in a head
 * at the centre of the target's facing edge (play-arrows.ts). A card on the
 * shown board, in an open zone panel or in a rail pile gets a ring; a player
 * or a card on a board not shown, the arrow alone under the seat's chip
 * (its divided share on the chip's corner); another
 * stack object, a bracket along the drawer's edge. Chip arrows run in the gap
 * under the chip band, never across chip text. No arrow crosses the pile rail: one to the board passes over it in
 * that gap. A gone or illegal target's arrow is
 * dashed. A new arrow draws in, then its head and ring settle. */
export function PlayStackArrows({ table, source, cards, shown: ids }: {
  table: RefObject<HTMLElement | null>;
  source: RefObject<HTMLElement | null>;
  /** The stack, bottom first, as PlayTableModel.stack. */
  cards: readonly PlayCard[];
  shown: readonly (string | null | undefined)[];
}) {
  const [marks, setMarks] = useState<readonly Mark[]>([]);
  const shown = [...new Set(ids)]
    .flatMap((id) => cards.find((card) => card.id === id) ?? []);
  const key = JSON.stringify(shown.map((card) => [card.id, card.onStack?.tone, card.onStack?.targets]));
  useEffect(() => {
    const root = table.current;
    const from = source.current;
    if (!root || !from) return;
    let frame = 0;
    const measure = () => setMarks((prev) => {
      const next = arrowMarks(root, from, shown);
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
    from.addEventListener('scroll', measure, true);
    return () => { cancelAnimationFrame(frame); cancelAnimationFrame(queued); observer?.disconnect(); mutations?.disconnect(); root.removeEventListener('scroll', measure, true); from.removeEventListener('scroll', measure, true); };
  }, [key, table, source]);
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
  /** A divided amount's share, on the ring's corner: a player's hangs at the
   * foot, as the bar covers what is above the chips. */
  readonly share?: { readonly x: number; readonly y: number; readonly text: string } | undefined;
  readonly gone?: boolean | undefined;
  /** Present but no longer legal: dashed, its ring dashed too. */
  readonly illegal?: boolean | undefined;
}

function arrowMarks(root: HTMLElement, stack: HTMLElement, cards: readonly PlayCard[]): Mark[] {
  const frame = root.getBoundingClientRect();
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
  // Shares already on each seat chip: the next one sits left of them.
  const onChip = new Map<string, number>();
  const rail = root.querySelector('[data-play-rail]')?.getBoundingClientRect();
  // Where the lane passes left of the rail, when the rail shows.
  const past = rail && rail.width > 0 && Number.isFinite(lane) ? rail.left - frame.left - LANE : null;
  // A bend onto the lane stays in the gutter right of the rail.
  const floor = past !== null && rail ? rail.right - frame.left + 2 : undefined;
  const hangs = root.contains(stack) ? null : stack.getBoundingClientRect();
  for (const card of cards) {
    const from = find(stack, card.id);
    if (!from) continue;
    // The button's preview hangs over the chip band: its arrows leave it under the chips.
    const edge = (hangs ?? from).left - frame.left, row = { x: edge, y: from.top + Math.min(from.height / 2, 40) - frame.top };
    const start = hangs && Number.isFinite(lane) ? { x: edge, y: Math.max(row.y, lane) } : row;
    const foot = hangs ? hangs.bottom - frame.top : Infinity;
    const under = (route: Route) => start.y > foot - CORNER ? fromUnder(route, start, foot) : route;
    const tone = card.onStack?.tone ?? 0;
    for (const [i, target] of (card.onStack?.targets ?? []).entries()) {
      const base = { key: `${card.id}>${i}`, tone, gone: target.gone, illegal: target.legal === false };
      const share = (ring: Box, left = 0, below = false) => target.share ? { share: { x: ring.x + ring.width - left, y: below ? ring.y + ring.height : ring.y, text: target.share } } : {};
      const onStack = target.stack ? find(stack, target.stack) : null;
      if (onStack) {
        marks.push({ ...base, ...toStackObject(row, hangs ? { ...local(onStack), x: edge } : local(onStack), hangs ? 11 : undefined) });
        continue;
      }
      // A card in a closed pile of the rail: the arrow ends on the pile.
      const onBoard = target.card ? boardBox(layout, target.card)
        ?? (target.pile ? root.querySelector(`[data-play-pile="${CSS.escape(target.pile)}"] > button`)?.getBoundingClientRect() ?? null : null) : null;
      const inRail = !!onBoard && !!rail && rail.width > 0 && onBoard.left >= rail.left - 1 && onBoard.top < rail.bottom && onBoard.bottom > rail.top;
      if (onBoard) {
        const ring = grow(local(onBoard), RING);
        // Never across the pile rail: a rail pile is met from the stack's side,
        // any other card by the lane over the rail's top, down from its left
        // (from above a card that reaches under the lane's turn).
        const route = under(inRail ? toBox(start, ring, { beside: true })
          : past !== null && past < start.x - 20 ? toBox(start, ring, { past: { x: ring.x + ring.width < past ? past : Math.min(past, ring.x + ring.width / 2), y: lane }, floor }) : toBox(start, ring));
        marks.push({ ...base, ...route, ring: target.gone ? undefined : ring, ...share(ring) });
        continue;
      }
      const element = target.seat ? root.querySelector<HTMLElement>(`[data-play-seat="${CSS.escape(target.seat)}"]`) : null;
      const box = element?.getBoundingClientRect();
      const chip = box && box.width > 0 ? local(box) : null;
      if (!chip) continue;
      // A player, or a card on a board not shown: up into the seat's chip,
      // threading a gap between the chips of a lower row when the band wraps.
      const route = toSeat(start, chip, lane, riseAt(chip, chips.filter((c) => c.y >= chip.y + chip.height)), floor);
      if (!route) continue;
      const ring = grow(chip, RING), n = target.share ? onChip.get(target.seat!) ?? 0 : 0;
      if (target.share) onChip.set(target.seat!, n + 1);
      marks.push({ ...base, ...under(route), ...share(ring, n * 28, true) });
    }
  }
  return marks;
}
