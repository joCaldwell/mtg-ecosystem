import { useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import { settledBox } from './bar-flow.ts';
import type { PlayCard } from './play-model.ts';
import { PlayFaceView, useTextFace } from './PlayCardFace.tsx';
import { PlayImg, seatTone } from './PlayPanel.tsx';
import { TableSleeve } from './TableLook.tsx';
import { castSpots, laneBlocks, type CastSpots, type Lane } from './free-lane.ts';
import styles from './PlayCasts.module.css';

/** One spell or ability another player put on the stack, or several of the same. */
export interface PlayCast {
  readonly ids: readonly string[];
  readonly name: string;
  readonly card: PlayCard;
  /** How many of `ids` the table has shown; none yet keeps its place in the row. */
  readonly count: number;
  /** Triggers it made; only the row says so. */
  readonly triggers: number;
  readonly failed: 'countered' | 'fizzled' | null;
  readonly ability: boolean;
  /** Its player, when the row is another's. */
  readonly by?: { readonly name: string; readonly tone: number } | undefined;
}
/** What other players cast since the viewer last chose: a readable row while
 * a player's turn shows, then a list by player beside the hand. */
export interface PlayCasts {
  readonly log?: { readonly open: boolean; readonly id: string; readonly onToggle: () => void };
  readonly row: {
    readonly key: string; readonly name: string; readonly tone: number;
    /** "cast", "used", or both, after the player's name. */
    readonly did: string;
    readonly casts: readonly PlayCast[];
    readonly also: readonly { readonly name: string; readonly art: string | null; readonly count: number }[];
  } | null;
  readonly groups: readonly { readonly name: string; readonly tone: number; readonly casts: readonly PlayCast[] }[];
  /** How long the row's cards travel to the list, in ms; null puts them there at once. */
  readonly flight: number | null;
}

const words = (cast: PlayCast) => [cast.count > 1 && `×${cast.count}`, cast.by?.name, cast.ability && 'Ability', cast.failed && (cast.failed === 'countered' ? 'Countered' : 'Fizzled')]
  .filter((word): word is string => !!word);
const said = (casts: readonly PlayCast[]) => casts.filter((c) => c.count).map((c) => [c.name, ...words(c)].join(' ')).join(', ');
const px = (box: Lane) => ({ left: box.x, top: box.y, width: box.w, height: box.h });

function Face({ card }: { card: PlayCard }) {
  const { textFace, onFail } = useTextFace(card.face.image);
  if (card.faceDown) return card.sleeved ? <TableSleeve /> : <span className={styles.back}>{card.face.name}</span>;
  return <PlayFaceView face={card.face} textOnly={textFace(card.face)} priority="high" textFirst onFail={onFail} />;
}

/** The row and the list over the table's layout. */
export function PlayCastsView({ casts: { row, groups, flight, log }, layout, onDismiss }: {
  casts: PlayCasts; layout: RefObject<HTMLDivElement | null>; onDismiss?: (() => void) | undefined;
}) {
  const rowRef = useRef<HTMLDivElement>(null), layer = useRef<HTMLDivElement>(null), list = useRef<HTMLElement>(null);
  const [spots, setSpots] = useState<(CastSpots & { readonly key: string }) | null>(null);
  const placeKey = row && `${row.key}:${row.casts.length}`;
  // The row keeps its place while its cards come, unless one of the board's comes under it.
  useLayoutEffect(() => {
    const frame = layout.current;
    if (!frame || !placeKey) return;
    const blocks = laneBlocks(frame, rowRef.current);
    if (spots?.key === placeKey && (spots.dim || !blocks.some((b) => b.x < spots.box.x + spots.box.w && b.x + b.w > spots.box.x && b.y < spots.box.y + spots.box.h && b.y + b.h > spots.box.y))) return;
    const next = castSpots(frame, blocks, row!.casts.length);
    if (JSON.stringify({ ...next, key: placeKey }) !== JSON.stringify(spots)) setSpots({ ...next, key: placeKey });
  });
  // A row that goes leaves its own elements to travel: React is done with them.
  const shown = useRef<{ readonly key: string; readonly element: HTMLElement } | null>(null);
  useLayoutEffect(() => {
    const was = shown.current;
    shown.current = row && rowRef.current ? { key: row.key, element: rowRef.current } : null;
    if (was && was.key !== row?.key && flight !== null && layer.current) leave(was.element, layer.current, list.current, flight);
  });
  const at = spots?.key === placeKey ? spots : null;
  return <>
    {row && <div key={row.key} ref={rowRef} className={styles.row} aria-hidden="true" data-cast-row="" style={at ? undefined : { visibility: 'hidden' }}>
      {at?.dim && <span className={styles.dim} style={px(at.dim)} />}
      {at && <>
        <span className={styles.who} style={{ ...seatTone(row.tone), left: at.box.x + at.box.w / 2, top: at.box.y }}><b>{row.name}</b> {row.did}</span>
        {row.casts.map((cast, i) => cast.count > 0 && at.cards[i] && <span key={cast.ids[0]} className={styles.card} data-cast={cast.ids[0]} data-failed={cast.failed ?? undefined}
          style={{ ...px(at.cards[i]), '--game-card-w': `${at.cards[i].w}px` } as CSSProperties}>
          <Face card={cast.card} />
          <span className={styles.marks}>{[...words(cast), ...cast.triggers ? [`${cast.triggers} trigger${cast.triggers === 1 ? '' : 's'}`] : []].map((word) => <small key={word} data-bad={/^(Countered|Fizzled)$/.test(word) || undefined}
            style={word === cast.by?.name ? seatTone(cast.by.tone) : undefined} data-seat={word === cast.by?.name || undefined}>{word}</small>)}</span>
        </span>)}
        {row.also.length > 0 && <span className={styles.also} style={{ left: at.box.x + at.box.w / 2, top: at.foot, maxInlineSize: at.room }}>
          Also triggered {row.also.slice(0, 4).map(({ name, art, count }) => <span key={name} className={styles.chip}><PlayImg src={art} alt="" />{name}{count > 1 && ` ×${count}`}</span>)}
          {row.also.length > 4 && `and ${row.also.length - 4} more`}
        </span>}
      </>}
    </div>}
    <div ref={layer} className={styles.row} aria-hidden="true" />
    <div className={styles.said} role="status">{groups.map((g) => `${g.name}: ${said(g.casts)}`).join('. ')}</div>
    {groups.length > 0 && <CastList ref={list} groups={groups} log={log} layout={layout} onDismiss={onDismiss} />}
  </>;
}

/** Sends a row's cards to their names in the list; without motion they fade where they stand. */
function leave(row: HTMLElement, layer: HTMLElement, list: HTMLElement | null, ms: number) {
  const still = row.ownerDocument.defaultView?.matchMedia('(prefers-reduced-motion: reduce)').matches;
  row.dataset.leaving = '';
  layer.append(row);
  const cards = [...row.querySelectorAll<HTMLElement>('[data-cast]')];
  const tiles = new Map([...list?.querySelectorAll<HTMLElement>('[data-cast-ids]') ?? []].flatMap((tile) => tile.dataset.castIds!.split(' ').map((id) => [id, tile] as const)));
  for (const rest of row.children) if (still || !cards.includes(rest as HTMLElement)) rest.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ms * .7, fill: 'forwards' });
  if (!still) for (const card of cards) {
    const to = tiles.get(card.dataset.cast!)?.getBoundingClientRect(), from = card.getBoundingClientRect();
    if (!to) { card.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ms * .7, fill: 'forwards' }); continue; }
    // It shrinks to a strip of its picture where the name lies.
    const k = Math.min(.7, to.width / from.width), top = from.height * .16, foot = Math.max(0, from.height - top - to.height / k);
    card.animate([{ transform: 'none', clipPath: 'inset(0 round .4rem)' },
      { transform: `translate(${to.left - from.left}px, ${to.top - from.top - top * k}px) scale(${k})`, clipPath: `inset(${top}px 0 ${foot}px round .2rem)` }],
    { duration: ms, easing: 'cubic-bezier(.2, .7, .3, 1)', fill: 'forwards' });
    tiles.get(card.dataset.cast!)!.animate([{ opacity: 0 }, { opacity: 0, offset: .8 }, { opacity: 1 }], { duration: ms });
  }
  const timer = row.animate([{ opacity: 1 }, { opacity: 1 }], { duration: ms });
  timer.onfinish = timer.oncancel = () => row.remove();
}

/** Row heights in the list, in px: a name's largest and smallest, a heading (the list's or a player's), and the gap under a player or the list's heading. */
const LIST = { name: 28, least: 26, head: 20, gap: 8, wide: 230, narrow: 120, side: 14 };
/** The least height for a title, earlier actions, a player and one name. */
const LEAST = 3 * LIST.head + 2 * LIST.gap + LIST.least;
const BAR = '[data-play-prompt] [data-play-keep]';

function CastList({ ref, groups, log, layout, onDismiss }: { log: PlayCasts['log']; ref: RefObject<HTMLElement | null>; groups: PlayCasts['groups']; layout: RefObject<HTMLDivElement | null>; onDismiss: (() => void) | undefined }) {
  const play = usePlay();
  // Placed from its first paint: the first row's cards are already on their way to it.
  const [room, setRoom] = useState(() => layout.current && listRoom(layout.current, null));
  const measure = useRef(() => {});
  measure.current = () => {
    const frame = layout.current;
    if (!frame) return;
    setRoom((was) => { const next = listRoom(frame, was); return JSON.stringify(was) === JSON.stringify(next) ? was : next; });
  };
  useLayoutEffect(() => measure.current());
  useLayoutEffect(() => {
    const frame = layout.current;
    if (!frame) return;
    // The hand, the board and the decision bar each move what is free.
    const observer = new ResizeObserver(() => measure.current());
    for (const element of [frame, ...frame.querySelectorAll(`[data-play-hand], [data-play-field], [data-lower] [data-play-slot], [data-lower] > button, [data-play-prompt], ${BAR}`)]) observer.observe(element);
    return () => observer.disconnect();
  }, [layout, play.cards]);
  const total = groups.reduce((n, g) => n + g.casts.length, 0);
  const none = room?.height === 0;
  // Count the title and each player's heading with its grid gap. When the
  // oldest names give way, their empty groups give back their headings too.
  const heading = LIST.head + LIST.gap;
  const kept = groups.slice();
  let available = (room?.height ?? Infinity) - LIST.head - groups.length * heading;
  let more = 0;
  if (total * LIST.least > available) {
    available -= heading; // "earlier, in the log"
    while (kept.length && (total - more) * LIST.least > available) {
      const first = kept[0]!;
      const cut = total - more - Math.floor(available / LIST.least);
      if (cut < first.casts.length) {
        kept[0] = { ...first, casts: first.casts.slice(cut) };
        more += cut;
        break;
      }
      more += first.casts.length;
      kept.shift();
      available += heading;
    }
  }
  const line = kept.length ? Math.min(LIST.name, Math.floor(available / (total - more))) : LIST.name;
  const told = more > 0 && !kept.length && room ? toldShort(groups, room.across, room.byBar) : null;
  if (none && !told) return null;
  const title = room && room.width < 170 ? 'Since your turn' : 'Actions since your last turn';
  const show = (card: PlayCard, element: HTMLElement) => play.hover(card, element, true);
  return <section ref={ref} className={styles.list} aria-label="Actions since your last turn" data-cast-list=""
    style={{ inlineSize: room?.width, insetBlockEnd: room?.bottom, visibility: room ? undefined : 'hidden', '--game-cast-line': `${line}px` } as CSSProperties}
    onKeyDown={(e: KeyboardEvent) => { if (e.key === ' ') e.stopPropagation(); }}>
    {more > 0 && !told
      ? <button type="button" className={styles.log} disabled={!log} aria-controls={log?.id} aria-expanded={log?.open} onClick={log?.onToggle}>
        <span>{title}</span><span>{more} earlier, in the log</span>
      </button>
      : <>
        {!none && !told?.long && <p className={styles.title} aria-hidden="true">{title}</p>}
        {told && <p className={styles.more} data-over={none || undefined} data-long={told.long || undefined}
          style={room?.byBar ? { '--game-cast-room': `${room.across}px` } as CSSProperties : { maxInlineSize: room?.across }}>{told.text}</p>}
      </>}
    {kept.map((g) => <div key={g.name} role="group" aria-label={g.name} style={seatTone(g.tone)}>
      <p className={styles.head}><b>{g.name}</b></p>
      {g.casts.map((cast) => {
        const { card } = cast, art = play.settings.textCards || card.faceDown ? null : card.face.art ?? card.face.image, all = words(cast);
        const { name, size } = fitName(cast.name, all, room?.width ?? LIST.wide);
        return <button key={cast.ids[0]} type="button" className={styles.name} data-cast-ids={cast.ids.join(' ')} data-play-id={card.id} aria-label={[cast.name, ...all].join(', ')} style={{ '--game-cast-name': `${size}px` } as CSSProperties} aria-description="Hides this list"
          onPointerEnter={(e) => { if (e.pointerType !== 'touch') show(card, e.currentTarget); }} onPointerLeave={() => play.hover(null, null)}
          onFocus={(e) => show(card, e.currentTarget)} onBlur={() => play.hover(null, null)} onClick={() => { play.hover(null, null); onDismiss?.(); }}>
          <PlayImg src={art} alt="" data-whole={!card.face.art || undefined} /><b data-card-reference="">{name}</b>
          {all.map((tag) => <small key={tag} data-bad={/^(Countered|Fizzled)$/.test(tag) || undefined}>{tag}</small>)}
        </button>;
      })}
    </div>)}
  </section>;
}

/** Who did what, where no name has a row of its own: each player's latest, as many as fit one line of
 * `width`, and how many more. Beside the bar, give way instead of wrapping. */
function toldShort(groups: PlayCasts['groups'], width: number, byBar: boolean) {
  const limit = (width - (byBar ? 10 : 0)) / 7; // allow for the plate's padding
  const kept = groups.map((g) => g.casts.length);
  const action = (cast: PlayCast) => [cast.name.split(',')[0]!, ...words(cast)].join(' ');
  const line = () => groups.map((g, i) => {
    const from = g.casts.length - kept[i]!, rest = g.casts.slice(0, from).reduce((n, cast) => n + cast.count, 0);
    return `${g.name}: ${g.casts.slice(from).map(action).join(', ')}${rest ? ` and ${rest} more` : ''}`;
  }).join(' · ');
  while (line().length > limit && Math.max(...kept) > 1) kept[kept.indexOf(Math.max(...kept))]!--;
  const text = line();
  if (!byBar || text.length <= limit) return { text, long: text.length > limit };
  for (const group of groups.toReversed()) {
    const one = `${group.name}: ${action(group.casts.at(-1)!)}`;
    if (one.length <= limit) return { text: one, long: false };
  }
  return null;
}

/** A name whole in its row: a legend goes by its short name, then the size gives way. */
function fitName(full: string, tags: readonly string[], width: number) {
  const name = full.split(',')[0]!, size = (width - 14 - tags.reduce((sum, tag) => sum + tag.length * 6.5 + 14, 0)) / name.length / .54;
  return { name, size: Math.max(9, Math.min(13, Math.floor(size * 2) / 2)) };
}

/** The most a hand's fan rises over the hand's own edge, in px (PlayTable.module.css). */
const RISE = 13;

/** The free column left of the hand, from the table's foot up to the first
 * thing over it; with no width there, the one over the hand or the bar. The
 * viewer's draw comes while it stands: its first place (`was` null) leaves
 * room for one more card, so that card moves it nowhere. */
function listRoom(frame: HTMLElement, was: { readonly width: number; readonly beside: boolean } | null) {
  const outer = frame.getBoundingClientRect(), hand = frame.querySelector('[data-play-hand]');
  const boxes = (root: ParentNode | null | undefined, selector: string) => [...root?.querySelectorAll(selector) ?? []].map((el) => el.getBoundingClientRect()).filter((b) => b.width > 0);
  const { left, step } = handEdge(hand) ?? { left: outer.left + outer.width / 2, step: 0 };
  const beside = left - outer.left - LIST.side - 12, drawn = beside - step / 2, fits = (was?.beside ? beside : drawn) >= LIST.narrow;
  const width = Math.min(LIST.wide, fits ? Math.max(drawn, was?.beside ? Math.min(was.width, beside) : 0) : LIST.wide * .75);
  const over = (selector: string) => boxes(frame, selector).filter((b) => b.left - outer.left < LIST.side + width + 6).map((b) => ({ top: b.top - outer.top - 6, bottom: b.bottom - outer.top + 6 }));
  const bars = over('[data-play-prompt] > * > *');
  const foot = fits ? outer.height - LIST.side : Math.min(outer.height, hand ? hand.getBoundingClientRect().top - outer.top - RISE - 6 : outer.height);
  // A bar with no room under it is what the list stands on.
  const floor = Math.min(foot, ...bars.filter((b) => b.bottom > foot - LEAST).map((b) => b.top));
  const top = Math.max(0, ...[...over('[data-play-field] [data-play-card], [data-play-seats], [data-lower] > button'), ...bars].filter((b) => b.top < floor).map((b) => b.bottom));
  // With no room for a name the one line that says so goes right over the hand.
  const none = floor - top < LEAST;
  // The line stays at the foot, ending before the piles or the decision
  // bar's rim. Use the settled bar, not each frame of its width animation.
  const piles = frame.querySelector('[data-play-field]')?.getBoundingClientRect().right ?? outer.right;
  const edge = outer.top + foot;
  const prompts = none ? [...frame.querySelectorAll<HTMLElement>(BAR)].map(settledBox) : [];
  const end = Math.min(piles, ...prompts.filter((b) => b.top - 10 < edge && b.bottom + 10 > edge - LIST.head).map((b) => b.left - 32));
  const across = Math.max(0, Math.floor(end - outer.left - LIST.side));
  return { across, byBar: end < piles, beside: fits, width: Math.floor(width), height: none ? 0 : Math.round(floor - top), bottom: Math.round(outer.height - (none ? foot : floor)) };
}

/** The left edge the hand's cards come to rest at, whatever slides now, and how far apart they stand. */
function handEdge(hand: Element | null) {
  const slots = [...hand?.querySelectorAll<HTMLElement>(':scope > [data-play-slot]') ?? []].filter((slot) => slot.offsetWidth > 0);
  if (!hand || !slots.length) return null;
  const from = hand.getBoundingClientRect().left + hand.clientLeft - hand.scrollLeft;
  // A turned card reaches past its slot, which never turns; one still on its way to the hand is far from it.
  const reach = Math.min(0, ...slots.map((slot) => (slot.querySelector('[data-play-card]') ?? slot).getBoundingClientRect().left - slot.getBoundingClientRect().left).filter((past) => past > -.2 * slots[0]!.offsetWidth));
  return { left: from + slots[0]!.offsetLeft + reach, step: slots[1] ? slots[1].offsetLeft - slots[0]!.offsetLeft : slots[0]!.offsetWidth };
}
