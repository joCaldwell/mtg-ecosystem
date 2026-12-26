import { TableSleeve } from './TableLook.tsx';
import { Fragment, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { usePlay, type PlayContextValue } from './play-context.ts';
import { dragQuiet, useDrop } from './play-drag.tsx';
import { candidateSplit, decodeHandles, fitLane, groupCards, pileCandidates, rowStacks, tappedParts, type PlayStackSplit } from './play-groups.ts';
import { linkLabel, type PlayLane, type PlayPile, type PlaySeat, type PlayZone } from './play-model.ts';
import { FaceDownMark, PlayCardView, PlayFaceView } from './PlayCard.tsx';
import { seenFaceDown } from './play-badges.ts';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayManaText } from './PlayMana.tsx';
import { FIT, RATIO } from './play-fit.ts';
import type { FitResult } from './play-fit.ts';
import { FIELD_SLOTS, useSlide } from './play-table-motion.ts';
import styles from './PlayTable.module.css';

/** Arrow keys move focus between cards: left and right along a row (the
 * hand is the last row), up and down to the nearest card in the next row.
 * The preview follows focus. Returns whether focus moved. */
export function moveFocus(table: HTMLElement, from: HTMLElement, key: string): boolean {
  const step = key === 'ArrowLeft' ? -1 : key === 'ArrowRight' ? 1 : key === 'ArrowUp' ? -1 : key === 'ArrowDown' ? 1 : 0;
  if (!step || !from.hasAttribute('data-play-card')) return false;
  // Opponents face the viewer. Their front rows form one band above ours.
  const rivals: HTMLElement[][] = [], own: HTMLElement[][] = [];
  for (const band of table.querySelectorAll<HTMLElement>('[data-play-row], [data-play-hand]')) {
    const cards = band.querySelectorAll<HTMLElement>('[data-play-card]');
    const row = band.dataset.playRow;
    if (row) (rivals[Number(row)] ??= []).push(...cards);
    else own.push([...cards]);
  }
  const bands = [...rivals.reverse(), ...own].filter(cards => cards.length > 0);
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

/** Focus for a board decision whose opener is leaving: the board's first
 * candidate, else a pile holding one, else the table, never the page. */
export function focusBoardChoice(table: HTMLElement | null | undefined): void {
  (table?.querySelector<HTMLElement>('[data-play-field] [data-play-card][data-candidate]')
    ?? table?.querySelector<HTMLElement>('[data-play-rail] [data-play-pile][data-candidates] > button') ?? table)?.focus({ preventScroll: true });
}

/** The battlefield background: a drag-box selects, a plain click clears. */
export function Battlefield({ children, seat, order, mat }: { mat?: boolean; children: ReactNode; seat?: PlaySeat | undefined;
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
    if ((e.target as HTMLElement).closest('[data-play-card], [data-play-amount], button, input, a, [data-play-keep]')) return;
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
  return <div ref={field} className={styles.field} data-away={seat?.note?.away || undefined} data-play-field={mat ? undefined : ''} data-play-mat={mat ? '' : undefined} role="group" aria-label={seat ? `${seat.name}: battlefield` : 'Battlefield'}
    {...drop.state}
    onPointerDown={down} onPointerMove={move} onPointerUp={up}
    onPointerCancel={() => { start.current = null; setBox(null); }}
    // Lanes overlap rather than scroll; a corner button at the edge must not
    // scroll the board sideways when it takes focus.
    onScroll={(e) => { if (!mat && e.currentTarget.scrollLeft) e.currentTarget.scrollLeft = 0; }}>
    {children}
    {box && <span className={styles.box} style={box} aria-hidden="true" />}
  </div>;
}

/** Where an opening hand is chosen: with `drops`, a card dropped around the hand
 * goes to the battlefield it stands in for. */
export function OpeningField({ drops, children }: { drops: boolean; children: ReactNode }) {
  const drop = useDrop({ zone: 'battlefield' }, false, false, drops);
  return <div ref={drop.ref} className={styles.opening} {...drop.state}>{children}</div>;
}

export function LaneView({ lane, zone = 'battlefield', gap = FIT.slotGap, attackerGap = gap, wrap, seat }: {
  lane: PlayLane; zone?: string;
  /** The shown seat whose board this lane is on. */
  seat?: string | undefined;
  /** The fitted gap between slots; below FIT.slotGap the cards overlap. */
  gap?: number | undefined;
  /** The same after an attacker. */
  attackerGap?: number | undefined;
  /** The row overlaps as far as it may and still wraps (play-fit wraps). */
  wrap?: boolean | undefined;
}) {
  const { adapter } = usePlay();
  const split = candidateSplit(adapter), groups = groupCards(lane.cards, split);
  const drop = useDrop({ zone, lane: lane.id, ...(seat ? { seat } : {}) }, !!adapter.ordersRows, false, true, undefined, adapter.ordersRows ? rowStacks(groups) : undefined);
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
  const shifts = (g: number) => { const shift = groups.length ? Math.min(0, g - FIT.slotGap) : 0; return [shift, g < 0 ? g * RATIO - FIT.slotGap : shift] as const; };
  // While its cards are chosen, what a choice sets beside its stack moves no card before it: the lane, else
  // centred, starts as much later as it grew, where the row has the room.
  const width = (some: typeof groups) => {
    const { slots, tapped, attached, covered = 0, split: parted = 0 } = fitLane(some.flatMap(({ cards }) => cards), split);
    // A partly tapped stack's shift (splitShift) is at most 11px.
    return `calc(${slots + (RATIO - 1) * tapped} * var(--game-card-w) + ${slots * FIT.slotGap + attached * FIT.tuck + covered * FIT.sliver + parted * 11}px)`;
  };
  const beside = gap === FIT.slotGap && (adapter.cardDrops || groups.some(({ ids }) => ids.some((id) => adapter.pile?.(id)))) ? groups.filter((group) => group.beside) : [];
  const grown = beside.length > 0 && { '--game-lane-grown': width(beside), '--game-lane-cards': width(groups) };
  const [shift, wide] = shifts(gap), [attackerShift, attackerWide] = shifts(attackerGap);
  return <div ref={drop.ref} className={styles.lane} role="group" aria-label={lane.label} data-play-lane=""
    data-overlap={shift < 0 || undefined} data-wrap={wrap || undefined} data-grown={grown ? '' : undefined}
    style={grown ? grown as CSSProperties : shift < 0 ? { '--game-lane-shift': `${shift}px`, '--game-lane-wide': `${wide}px`,
      '--game-attacker-shift': `${attackerShift}px`, '--game-attacker-wide': `${attackerWide}px` } as CSSProperties : undefined} {...drop.state}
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
export function laneOrder(lane: PlayLane, split: PlayStackSplit | undefined) {
  return groupCards(lane.cards, split).map(({ ids, cards }) => `${ids[0]}:${cards.filter((c) => c.tapped).length}`).join(' ');
}

/** A rail stack's label and count, above its cards. */
function StackHead({ label, count }: { label: string; count: number }) {
  return <span className={styles.stackHead} aria-hidden="true">
    <span className={styles.stackLabel}>{label}</span><span className={styles.stackCount}>{count}</span>
  </span>;
}

export function PlayTableRail({ railRef, label, board, zones, piles, overlayOpen, overlayAnchor }: {
  railRef: RefObject<HTMLElement | null>;
  label: string;
  board: PlaySeat | undefined;
  zones: readonly PlayZone[];
  piles: readonly PlayPile[];
  overlayOpen: boolean;
  overlayAnchor: string | null | undefined;
}) {
  return <aside ref={railRef} className={styles.rail} aria-label={label} data-play-rail=""
    style={{ '--game-rail-stacks': zones.length + piles.length } as CSSProperties}>
    {/* The shown board's own zones, else the viewer's, set back while another board is shown. */}
    {zones.length > 0 && <div className={styles.zones} data-dim={board && !board.zones ? '' : undefined}>
      {zones.map((zone) => <ZoneView key={zone.id} zone={zone} />)}
    </div>}
    {/* The shown board's own piles stay bright; the viewer's are set back. */}
    <div className={styles.piles} data-dim={board && !piles.every((pile) => pile.seat === board.id) ? '' : undefined}>{piles.map((pile) => <PileView key={pile.id} pile={pile}
      open={overlayOpen && overlayAnchor === pile.id} />)}</div>
  </aside>;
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
    <summary>Emblem <strong data-emblem-words="">{name}</strong></summary>
    <div data-emblem-words=""><PlayManaText text={text} /></div>
    {actions.map((action) => <button key={action.id} type="button" disabled={action.disabled} onClick={() => action.onSelect?.()}>{action.label}</button>)}
  </details>;
}

/** In play the hand fans on a gentle arc, flattening from 8 cards to flat at
 * FAN_FLAT (PlayTable.module.css shapes it from each card's index and the count). */
const FAN_FLAT = 12;

/** Reordering the hand reads like the battlefield: while a card is held
 * over the hand it leaves its place and the cards beside the pointer slide
 * apart to open a card-wide gap (no slide under reduced motion). */
export function HandView({ hand, scroll, inPlay, fitted }: { hand: PlayZone; scroll: boolean; inPlay: boolean;
  /** How the table will size a hand of `count` cards. */
  fitted?: ((count: number) => Pick<FitResult, 'hand' | 'handStep' | 'handScroll'>) | undefined }) {
  const { adapter, dragging } = usePlay();
  const n = hand.cards.length;
  // Cards held over the hand from elsewhere are counted in as they arrive, so
  // the hand makes its room then and the drop moves none of its cards.
  const joining = (ids: readonly string[]) => adapter.intoHand?.(ids) ?? ids;
  const grown = (ids: readonly string[]) => {
    const more = joining(ids).filter((id) => !hand.cards.some((card) => card.id === id)).length;
    const next = more ? fitted?.(n + more) : undefined;
    return next && { scroll: next.handScroll, vars: { '--game-hand-w': `${next.hand}px`, '--game-hand-step': `${next.handStep}px` } };
  };
  const drop = useDrop({ zone: hand.id }, true, false, true, (ids) => grown(ids)?.vars);
  // A hand card held over the hand gives up its place to the gap.
  const over = drop.before !== undefined;
  const lifted = (id: string) => over && Boolean(dragging?.includes(id));
  // The fan turns each card for the order the drop will leave, so none turns again as it lands.
  const taken = over ? joining(dragging ?? []) : [];
  // A drag the hand takes nothing of still shows one place.
  const held = taken.length ? taken : dragging?.slice(0, 1) ?? [];
  const order = over ? previewOrder(hand.cards.map((card) => card.id), held, drop.before ?? null) : hand.cards.map((card) => card.id);
  const fan = inPlay && order.length < FAN_FLAT;
  const room = over ? grown(dragging ?? []) : undefined;
  // The held cards' middle place in that order, which the gap's outline takes.
  const gapAt = over ? order.findIndex((id) => held.includes(id)) + (held.length - 1) / 2 : 0;
  useSlide(drop.ref, `${hand.cards.map((card) => lifted(card.id) ? `(${card.id})` : card.id).join(' ')}|${String(drop.before)}`);
  return <div ref={drop.ref} className={styles.hand} role="group" data-play-hand="" aria-label={`${hand.label}, ${n} ${n === 1 ? 'card' : 'cards'}`}
    data-scroll={(room ? room.scroll : scroll) || undefined} data-fan={fan || undefined} style={{ '--game-fan-n': order.length, '--game-held': held.length || 1, '--game-gap-i': gapAt, ...room?.vars } as CSSProperties}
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
  const text = play.settings.textCards || !(top && (seenFaceDown(top) ?? top.face).image);
  const empty = pile.count === 0;
  const hasMenu = (play.adapter.pileMenu?.(pile.id).length ?? 0) > 0;
  const choices = pileCandidates([pile], play.adapter);
  const lit = pileLit(pile, play.lit);
  const ids = play.linked;
  const linked = !open && ids && (top && ids.has(top.id) || pile.ids?.some((id) => ids.has(id)));
  const links = top && linkLabel(top);
  // The top card is the pointer's card, as any card on the table is: again
  // when another takes its place under a resting pointer (not while the
  // keyboard is on a card), and once the pointer moves on after a drop or
  // over a pile that was empty (neither brings an enter here).
  const button = useRef<HTMLButtonElement>(null);
  // Set while a mouse or pen is over the pile: a tap leaves `:hover` behind.
  const pointer = useRef<{ heard?: string } | null>(null);
  const enter = (element: HTMLElement) => {
    if (!top || !pointer.current || dragQuiet(element) || play.yields(element)) return;
    pointer.current.heard = top.id;
    play.hover(top, element);
  };
  useLayoutEffect(() => {
    const element = button.current;
    if (pointer.current?.heard && element?.matches(':hover') && !element.ownerDocument.activeElement?.closest('[data-play-slot]')) enter(element);
  }, [top?.id]); // eslint-disable-line react-hooks/exhaustive-deps
  /** The menu by right-click or key: the pile's own, else its top card's. */
  const openMenu = (element: HTMLElement, x: number, y: number) => {
    if (hasMenu) play.openPileMenu(pile.id, x, y, element);
    else if (top && pile.topMenu) play.openMenu({ id: top.id, ids: play.selected.has(top.id) ? [...play.selected] : [top.id], group: [], zone: pile.id,
      name: (seenFaceDown(top) ?? top.face).name }, x, y, element);
    else return false;
    return true;
  };
  return <div ref={drop.ref} className={`${styles.stack} ${styles.pile}`} data-play-pile={pile.id} data-empty={empty || undefined}
    data-open={open || undefined} data-candidates={choices || undefined} {...drop.state}>
    <StackHead label={pile.label} count={pile.count} />
    <button ref={button} type="button" className={styles.pileCard} data-play-id={top?.id} data-linked={linked || undefined} data-lit={lit} data-current={top?.current}
      aria-label={`${pile.label}, ${pile.count} ${pile.count === 1 ? 'card' : 'cards'}${top ? `, ${pile.revealed ? 'revealed' : ''} top card ${seenFaceDown(top) ? `${seenFaceDown(top)!.name}, face down` : top.face.name}`.replace(',  ', ', ') : ''}${links ? `, ${links}` : ''}${choices ? `, ${choices} to choose` : ''}. ${open ? 'Close' : 'Open'}`}
      disabled={!play.adapter.openPile}
      data-drag={pile.dragId ? '' : undefined}
      onPointerDown={(e) => { if (pile.dragId) play.beginDrag(e, [pile.dragId]); }}
      onClick={() => { play.hover(null, null); play.adapter.openPile?.(pile.id); }}
      onContextMenu={(e) => {
        e.preventDefault();
        play.hover(null, null);
        if (!openMenu(e.currentTarget, e.clientX, e.clientY)) play.adapter.openPile?.(pile.id);
      }}
      onKeyDown={(e) => {
        if (!(e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) return;
        const box = e.currentTarget.getBoundingClientRect();
        if (openMenu(e.currentTarget, box.left + box.width / 2, box.top + box.height / 2)) e.preventDefault();
      }}
      onFocus={(e) => { if (top && e.currentTarget.matches(':focus-visible')) play.hover(top, e.currentTarget); }}
      onBlur={() => { if (!pointer.current) play.hover(null, null); }}
      onPointerEnter={(e) => { if (e.pointerType !== 'touch') { pointer.current = {}; enter(e.currentTarget); } }}
      onPointerMove={(e) => { if (e.pointerType !== 'touch' && (pointer.current ??= {}).heard !== top?.id) enter(e.currentTarget); }}
      onPointerLeave={(e) => { pointer.current = null; if (top && !play.yields(e.currentTarget)) play.hover(null, null); }}>
      {empty ? null
        : top && pile.revealed ? <>
          <PlayFaceView face={top.face} textOnly={text} />
          <span className={styles.eye} aria-hidden="true"><PlayIcon name="eye" /></span>
        </>
        // A face-down top card, such as one exiled face down, shows its back
        // unless the viewer may look at it.
        : top && !top.faceDown ? <PlayFaceView face={top.face} textOnly={text} />
        : top && seenFaceDown(top) ? <><PlayFaceView face={seenFaceDown(top)!} textOnly={text} /><FaceDownMark /></>
        : pile.sleeved || top?.sleeved ? <TableSleeve deck />
        : <span className={styles.back} aria-hidden="true" />}
      {choices > 0 && <span className={styles.pileChoices} aria-hidden="true"><PlayIcon name="target" />{choices}</span>}
    </button>
  </div>;
}
