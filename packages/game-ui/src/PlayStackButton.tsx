import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { FloatPanel } from './FloatPanel.tsx';
import { usePlay } from './play-context.ts';
import { useDismiss } from './play-dismiss.ts';
import { useDrop } from './play-drag.tsx';
import type { PlayCard, PlayZone } from './play-model.ts';
import { candidateCount } from './play-groups.ts';
import { PlayIcon } from './PlayIcon.tsx';
import { PlayEffectArt } from './PlayEffects.tsx';
import { FOLD_AT, foldRows, seatStyle, stackLabel, stackLine, stackName, useRetry, type PlayStackOrder } from './PlayStack.tsx';
import { TableBarButton, TableBarIcon } from './TableBar.tsx';
import styles from './PlayStackButton.module.css';

/** The pointer's rest on the button before its preview opens, and its time to cross from one to the other. */
const PEEK_MS = 150, LINGER_MS = 220;
/** The preview hangs this far under the bar. */
const UNDER_BAR = 3;
/** Past this many rows each one's line stays on one line; up to it, three. */
const LONG_AT = 6;

/** Whose a stack object is, in the preview: "Your trigger", "Opponent 1". */
function owned(card: PlayCard): string {
  const info = card.onStack, what = info?.kind ?? (info?.copy ? 'copy' : null);
  if (!info?.tone) return what ? `Your ${what}` : 'Yours';
  return what ? `${info.controller}: ${what}` : info.controller;
}

/** What the open preview points at: PlayTable draws its target arrows. */
export interface StackPeek { readonly source: RefObject<HTMLElement | null>; readonly shown: string | null }

/** The stack's button, which the host puts in its top bar's room for it
 * (PlayTable's `stackSlot`). It shows the top object's art, ringed in its controller's
 * colour and round for an ability, and the count; with nothing on the stack,
 * a plain glyph. Pointing at it or focusing it previews every object and
 * draws the target arrows of the one pointed at, else the top one's; a press
 * opens the whole stack (PlayStack) in the side drawer and closes it again.
 * A card dropped on it goes on the stack, where the host allows it. */
export function PlayStackButton({ zone, order, arrivals, open, list, button, action, onPeek, onToggle }: {
  zone: PlayZone;
  /** Objects the viewer is ordering: they count, and lead the preview. */
  order?: PlayStackOrder | null | undefined;
  /** Until they land, the tile stays as it was; the count is already right. */
  arrivals: StackArrivals;
  /** The stack is open in the drawer, which leaves nothing to preview. */
  open: boolean;
  /** The open stack's id, for aria-controls. */
  list: string;
  button: RefObject<HTMLButtonElement | null>;
  /** The preview's own command, such as the playtester's "Resolve top". */
  action?: ReactNode;
  /** The preview's object in view, null as it closes. */
  onPeek: (peek: StackPeek | null) => void;
  onToggle: (keyboard: boolean) => void;
}) {
  const play = usePlay(), drop = useDrop({ zone: zone.id }, false);
  const panel = useRef<HTMLDivElement>(null);
  const [peeked, setPeeked] = useState(false);
  const cards = [...order?.cards ?? [], ...[...zone.cards].reverse()];
  const top = zone.cards.at(-1) ?? order?.cards[0], count = cards.length;
  const tile = arrivals.flying.length ? arrivals.before : top;
  const choices = candidateCount(zone.cards, play.adapter);
  const wants = Boolean(order?.cards.length) || zone.cards.some((card) => { const offer = play.adapter.candidate?.(card.id); return offer && !offer.quiet; });
  if (peeked && (open || !count || play.dragging)) setPeeked(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  function stop() { if (timer.current) clearTimeout(timer.current); timer.current = null; }
  const wait = (ms: number, act: () => void) => { stop(); timer.current = setTimeout(act, ms); };
  useEffect(() => stop, []);
  // Never over another open menu or panel; the card preview is neither.
  const peek = () => { if (!button.current?.ownerDocument.querySelector('[popover]:popover-open:not([aria-hidden])')) setPeeked(true); };
  const leave = () => wait(LINGER_MS, () => {
    if (!button.current?.matches(':focus-visible') && !panel.current?.querySelector(':focus-visible')) setPeeked(false);
  });
  const id = useId();
  return <div ref={drop.ref} className={styles.slot} {...drop.state} data-play-stack-button="" data-open={open || undefined} data-wants={wants || undefined}>
    <TableBarButton ref={(element) => { button.current = element; }} className={styles.button} label={`${stackLabel(count)}${top ? `: ${topName(top)} on top` : ''}${choices ? `, ${choices} to choose` : wants ? ', choice waiting' : ''}`}
      title={count ? '' : 'Stack'} badge={count || undefined} aria-expanded={open} aria-controls={open ? list : undefined} aria-describedby={peeked ? id : undefined}
      icon={<span className={styles.face} data-stack-top={tile?.id}><Tile key={tile?.face.art ?? tile?.face.image} card={tile} /></span>}
      onPointerEnter={(e) => { if (e.pointerType !== 'touch' && !play.dragging) { if (peeked) stop(); else wait(PEEK_MS, peek); } }}
      onPointerLeave={(e) => { if (e.pointerType !== 'touch') leave(); }}
      // Focus handed back by the drawer or the preview must not open it again.
      onFocus={(e) => { if (e.currentTarget.matches(':focus-visible') && !e.relatedTarget?.closest('[data-play-stack], [data-play-peek]')) peek(); }}
      onClick={(e) => { stop(); onToggle(e.detail === 0); }} />
    {choices > 0 && <span className={styles.choices} aria-hidden="true"><PlayIcon name="target" />{choices}</span>}
    {peeked && button.current && <StackPreview root={panel} id={id} button={button.current} onPeek={onPeek} cards={cards} order={order?.cards.length ?? 0} action={action}
      onClose={() => { stop(); setPeeked(false); }} onEnter={stop} onLeave={leave} />}
  </div>;
}

const topName = (card: PlayCard) => [stackName(card), [card.onStack?.kind, card.onStack?.copy && 'copy'].filter(Boolean).join(' ')].filter(Boolean).join(' · ');

/** The top object's art, else its face; the glyph with neither, or with text cards on. */
function Tile({ card }: { card: PlayCard | undefined }) {
  const { settings } = usePlay();
  const [failed, setFailed] = useState(false);
  const retry = useRetry(() => setFailed(true));
  const image = failed || settings.textCards ? null : card?.face.art ?? card?.face.image;
  if (!card || !image) return <TableBarIcon name="stack" />;
  return <PlayEffectArt key={retry.attempt} image={image} name={stackName(card)} onError={retry.error} className={`${styles.tile} ${card.onStack?.ability ? styles.round : ''}`} style={seatStyle(card.onStack?.tone)} />;
}

function StackPreview({ root, id, button, onPeek, cards, order, action, onClose, onEnter, onLeave }: {
  root: RefObject<HTMLDivElement | null>;
  id: string;
  button: HTMLElement;
  onPeek: (peek: StackPeek | null) => void;
  /** Every object, the first to resolve first. */
  cards: readonly PlayCard[];
  /** How many of them the viewer is still ordering. */
  order: number;
  action: ReactNode;
  onClose: () => void;
  onEnter: () => void;
  onLeave: () => void;
}) {
  const [pointed, setPointed] = useState<string | null>(null);
  useDismiss(root, onClose, { toggle: button, anchor: button });
  // Escape closes the preview first, wherever focus is: a hovered one holds
  // no focus, and the table's own Escape would act under it.
  const closing = useRef(onClose);
  closing.current = onClose;
  useEffect(() => {
    const page = button.ownerDocument;
    const escape = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.isComposing) return;
      e.preventDefault();
      e.stopPropagation();
      closing.current();
    };
    page.addEventListener('keydown', escape, true);
    return () => page.removeEventListener('keydown', escape, true);
  }, [button]);
  // Focus on the preview's command returns to the button as it goes.
  useLayoutEffect(() => {
    const element = root.current;
    return () => { if (element?.contains(element.ownerDocument.activeElement)) button.focus({ preventScroll: true }); };
  }, [root, button]);
  const top = cards[order] ?? cards[0]!, stack = cards.slice(order + 1);
  const rows = [...cards.slice(0, order).map((card) => ({ card, ids: [card.id] })), ...order < cards.length ? [{ card: top, ids: [top.id] }] : [], ...foldRows(stack, cards.length - order >= FOLD_AT)];
  const shown = cards.some((card) => card.id === pointed) ? pointed : top.id;
  useLayoutEffect(() => onPeek({ source: root, shown }), [root, shown, onPeek]);
  useLayoutEffect(() => () => onPeek(null), [onPeek]);
  return <FloatPanel panelRef={root} className={styles.preview} data-play-peek="" role="group" aria-label="On the stack" prefer="below" layoutKey={rows.map(({ card }) => card.id).join()}
    source={() => {
      const box = button.getBoundingClientRect(), bar = button.closest('header')?.getBoundingClientRect() ?? box;
      // FloatPanel stands 8px off its source.
      return { left: box.left, right: box.right, top: box.top, bottom: bar.bottom + UNDER_BAR - 8 };
    }}
    onPointerEnter={onEnter} onPointerLeave={(e) => { setPointed(null); if (e.pointerType !== 'touch') onLeave(); }}
    onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); }}>
    <ul id={id} className={styles.rows} data-long={rows.length > LONG_AT || undefined}>
      {rows.map(({ card, ids }) => <li key={card.id} className={styles.row} style={seatStyle(card.onStack?.tone)} data-play-id={card.id} data-shown={card.id === shown || undefined}
        onPointerEnter={() => setPointed(card.id)}><PreviewRow card={card} count={ids.length} /></li>)}
    </ul>
    {action && <div className={styles.action}>{action}</div>}
  </FloatPanel>;
}

function PreviewRow({ card, count }: { card: PlayCard; count: number }) {
  const { settings } = usePlay();
  // Art that fails to load, asked again, gives way to the face's image.
  const [failed, setFailed] = useState(false);
  const retry = useRetry(() => setFailed(true));
  const art = failed || settings.textCards ? null : card.face.art, info = card.onStack;
  return <>
    <PlayEffectArt key={art ? retry.attempt : 'face'} image={art ?? card.face.image} name={card.face.name} onError={art ? retry.error : undefined}
      className={`${styles.thumb} ${info?.ability ? styles.round : ''}`} />
    <span className={styles.text}>
      <b className={styles.name}>{stackName(card)}{count > 1 && ` · ×${count}`}</b>
      <span className={styles.sub}>{stackLine(card, owned(card)) ?? owned(card)}{info?.casting && ` · ${info.casting}`}</span>
    </span>
  </>;
}

/** Where the stack shows its top object: the open drawer, the card to answer or the button. */
export type StackPlace = 'list' | 'answer' | 'button';

/** What just went on the stack: the newest object of each player who added some, on its way, and what was on top before. */
export interface StackArrivals {
  readonly cards: readonly PlayCard[];
  readonly flying: readonly { readonly key: string; readonly card: PlayCard }[];
  readonly before: PlayCard | undefined;
  /** Where they fly to. */
  readonly place: StackPlace;
}

/** The objects `cards` gained, while they fly for `ms`; `landed` ends one. Newer ones end those still on their way, and so does
 * the end of the `place` they fly to or an opened drawer; a card to answer waits for those bound for the button. */
export function useStackArrivals(cards: readonly PlayCard[], ms: number, place: StackPlace) {
  const [state, setState] = useState<StackArrivals>({ cards, flying: [], before: undefined, place });
  let now = state;
  if (cards.length !== state.cards.length || cards.some((card, i) => card.id !== state.cards[i]!.id)) {
    const known = new Set(state.cards.map((card) => card.id));
    // A card the viewer just played stands there under its hand's id until the host's own object takes its place: one arrival.
    const played = state.cards.findIndex((card, i) => !card.onStack && cards[i]?.onStack && !known.has(cards[i].id)), taken = cards[played];
    const fresh = cards.filter((card) => !known.has(card.id) && card !== taken);
    const flying = state.flying.map((flight) => taken && flight.card === state.cards[played] ? { ...flight, card: taken } : flight);
    const moves = ms > 0 && typeof matchMedia === 'function' && !matchMedia('(prefers-reduced-motion: reduce)').matches;
    now = fresh.length ? { cards, flying: moves ? [...new Map(fresh.map((card) => [card.seat, { key: card.id, card }])).values()] : [], before: state.cards.at(-1), place }
      : { ...state, cards, flying: flying.filter((flight) => cards.some(({ id }) => id === flight.card.id)) };
  }
  if (now.flying.length && now.place !== place && (place === 'list' || now.place !== 'button')) now = { ...now, flying: [] };
  if (now !== state) setState(now);
  const landed = useCallback((key: string) => setState((was) => ({ ...was, flying: was.flying.filter((flight) => flight.key !== key) })), []);
  return { arrivals: now, landed };
}

/** One new object's small picture, from its player's board in Panorama, else
 * their seat (else the board shown), to where the stack shows its top: the
 * drawer, the card to answer or the button. What it lands on shows as it does. */
export function StackFlight({ table, button, id, card, own, ms, onLand }: {
  table: RefObject<HTMLElement | null>;
  button: RefObject<HTMLElement | null>;
  id: string;
  card: PlayCard;
  /** The viewer's own. */
  own: boolean;
  ms: number;
  onLand: (id: string) => void;
}) {
  const root = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const element = root.current!, seat = CSS.escape(card.seat ?? '');
    const seen = (selector: string) => [...table.current?.querySelectorAll<HTMLElement>(selector) ?? []].find((el) => el.getBoundingClientRect().width > 0);
    const middle = (el: HTMLElement) => { const box = el.getBoundingClientRect(); return { x: box.left + box.width / 2, y: box.top + box.height / 2 }; };
    const from = seen(own ? '[data-lower-mat]:not(:has(> [data-opponent-mat]))' : `[data-opponent-mat="${seat}"]`) ?? seen(`[data-play-seat="${seat}"]`) ?? seen('[data-play-field]');
    const row = seen(`[data-play-stack] [data-play-first="${CSS.escape(card.id)}"]`);
    const place = row?.closest<HTMLElement>('[data-stack-first]') ?? row ?? seen('[data-play-stack] [data-play-slot]') ?? seen('[data-play-answer]');
    const to = place ?? button.current;
    if (!from || !to) { onLand(id); return; }
    const start = middle(from), end = middle(to);
    Object.assign(element.style, { left: `${end.x}px`, top: `${end.y}px` });
    const flight = element.animate([{ translate: `${start.x - end.x}px ${start.y - end.y}px` }, { translate: '0px 0px' }], { duration: ms, easing: 'cubic-bezier(.3, .1, .3, 1)', fill: 'forwards' });
    const shows = place?.animate([{ opacity: 0 }, { opacity: 0, offset: .7 }, { opacity: 1 }], { duration: ms });
    flight.onfinish = () => onLand(id);
    return () => { flight.onfinish = null; flight.cancel(); shows?.cancel(); };
  }, []);
  return <span ref={root} className={styles.flight} aria-hidden="true" data-stack-flight={id}><Tile card={card} /></span>;
}

/** A host's departure beat for object `id` while the stack is closed: over
 * `ms`, the drawer's flight, its art lifts off the button and fades, then the
 * next one fades in. Returns the animations (none when the button does not
 * show `id`, or under reduced motion) so the host can finish them with its beat. */
export function departStack(root: ParentNode, id: string, ms: number): Animation[] {
  const face = root.querySelector<HTMLElement>(`[data-play-stack-button] [data-stack-top="${CSS.escape(id)}"]`);
  const slot = face?.closest<HTMLElement>('[data-play-stack-button]');
  if (!face || !slot || ms < 1 || matchMedia('(prefers-reduced-motion: reduce)').matches) return [];
  const ghost = face.cloneNode(true) as HTMLElement;
  ghost.removeAttribute('data-stack-top');
  ghost.classList.add(styles.ghost!);
  slot.append(ghost);
  const out = ghost.animate([{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'translateY(-.5rem)', offset: .7 }, { opacity: 0, transform: 'translateY(-.5rem)' }],
    { duration: ms, easing: 'cubic-bezier(.4, 0, .2, 1)', fill: 'forwards' });
  const gone = () => ghost.remove();
  out.addEventListener('finish', gone);
  out.addEventListener('cancel', gone);
  return [out, face.animate([{ opacity: 0 }, { opacity: 0, offset: .7 }, { opacity: 1 }], { duration: ms, easing: 'ease-out' })];
}
