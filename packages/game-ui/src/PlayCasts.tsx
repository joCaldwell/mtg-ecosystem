import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from 'react';
import { usePlay } from './play-context.ts';
import { settledBox } from './bar-flow.ts';
import type { PlayCard } from './play-model.ts';
import { PlayImg, seatTone } from './PlayPanel.tsx';
import { useFlip } from './PlayStack.tsx';
import { TableBarIcon } from './TableBar.tsx';
import styles from './PlayCasts.module.css';

/** One spell or ability another player put on the stack, or several of the same. */
export interface PlayCast {
  readonly ids: readonly string[];
  readonly name: string;
  readonly card: PlayCard;
  readonly count: number;
  readonly failed: 'countered' | 'fizzled' | null;
  readonly ability: boolean;
}
/** What other players cast since the viewer last chose, by player, listed beside the hand. */
export interface PlayCasts {
  readonly log?: { readonly open: boolean; readonly id: string; readonly onToggle: () => void };
  /** The list folded to its title line, as the player left it. */
  readonly fold: { readonly folded: boolean; readonly onToggle: () => void };
  readonly groups: readonly { readonly name: string; readonly tone: number; readonly casts: readonly PlayCast[] }[];
}

const words = (cast: PlayCast) => [cast.count > 1 && `×${cast.count}`, cast.ability && 'Ability', cast.failed && (cast.failed === 'countered' ? 'Countered' : 'Fizzled')]
  .filter((word): word is string => !!word);
/** A legend goes by its short name. */
const shortName = (cast: PlayCast) => cast.name.split(', ')[0]!;

/** The list's lines, by the first cast of each or by their words. */
const lines = (list: HTMLElement) => new Map([...list.querySelectorAll<HTMLElement>('button, p')].map((line) => [line.dataset.castIds?.split(' ')[0] ?? line.dataset.line ?? line.textContent, line]));

/** The list over the table's layout. A new line fades in, and the others glide to make room. */
export function PlayCastsView({ casts, layout }: {
  casts: PlayCasts; layout: RefObject<HTMLDivElement | null>;
}) {
  const list = useRef<HTMLElement>(null), { groups } = casts;
  useFlip(list, groups.flatMap((g) => g.casts.map((c) => c.ids[0])).join(' '), lines);
  return <>
    {/* Each new action is read once, whether the list is open or folded. */}
    <div className={styles.said} role="status" aria-atomic="false">{groups.flatMap((g) => g.casts.map((c) => <p key={c.ids[0]}>{`${g.name}: ${[c.name, ...words(c)].join(' ')}`}</p>))}</div>
    {groups.length > 0 && <CastList ref={list} casts={casts} layout={layout} />}
  </>;
}

/** Row heights in the list, in px: a name's largest and smallest, the title line, a heading, and the gap between them; then its widths. */
const LIST = { name: 28, least: 26, title: 24, head: 20, gap: 8, wide: 196, narrow: 148, side: 14 };
/** The least height for a title, earlier actions, a player and one name. */
const LEAST = LIST.title + 2 * LIST.head + 2 * LIST.gap + LIST.least;
const BAR = '[data-play-prompt] [data-play-keep]';

function CastList({ ref, casts: { groups, log, fold }, layout }: { casts: PlayCasts; ref: RefObject<HTMLElement | null>; layout: RefObject<HTMLDivElement | null> }) {
  const play = usePlay(), body = useId();
  // Placed from its first paint.
  const [room, setRoom] = useState(() => layout.current && listRoom(layout.current, null));
  const measure = useRef(() => {});
  measure.current = () => {
    const frame = layout.current;
    if (!frame) return;
    setRoom((was) => { const next = listRoom(frame, was); return JSON.stringify(was) === JSON.stringify(next) ? was : next; });
  };
  useLayoutEffect(() => measure.current());
  // Cards on the move are measured where they are, so look again once they rest.
  useEffect(() => {
    let current = true;
    const moves = layout.current?.getAnimations?.({ subtree: true }).filter((move) => move.effect?.getComputedTiming().endTime !== Infinity) ?? [];
    if (moves.length) void Promise.allSettled(moves.map((move) => move.finished)).then(() => { if (current) measure.current(); });
    return () => { current = false; };
  });
  // Once the table's own frame is there: with the first paint it isn't yet.
  useEffect(() => {
    const frame = layout.current;
    if (!frame) return;
    // The hand, the board and the decision bar each move what is free.
    const observer = new ResizeObserver(() => measure.current());
    for (const element of [frame, ...frame.querySelectorAll(`[data-play-hand], [data-play-hand] > [data-play-slot], [data-play-field], [data-lower-mat] [data-play-slot], [data-lower-mat] > button, [data-play-prompt], ${BAR}`)]) observer.observe(element);
    return () => observer.disconnect();
  }, [layout, play.cards]);
  const total = groups.reduce((n, g) => n + g.casts.length, 0);
  const none = room?.height === 0;
  // Count the title and each player's heading with its grid gap. When the
  // oldest names give way, their empty groups give back their headings too.
  const heading = LIST.head + LIST.gap;
  const kept = groups.slice();
  let available = (room?.height ?? Infinity) - LIST.title - groups.length * heading;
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
  // With no room for a name, one line says the latest, over whatever lies there.
  const latest = none ? toldShort(groups, room.across, room.byBar) : null, told = fold.folded ? null : latest;
  // Where that line shows, it folds: to the count alone where the title has no room.
  const tight = none && room.across < LIST.narrow;
  if (tight && !latest) return null;
  const count = groups.reduce((n, g) => g.casts.reduce((m, c) => m + c.count, n), 0);
  const show = (card: PlayCard, element: HTMLElement) => play.hover(card, element, true);
  return <section ref={ref} className={styles.list} aria-label="Actions since your last turn" data-cast-list=""
    style={{ inlineSize: none ? Math.min(room.width, room.across) : room?.width, insetBlockEnd: room?.bottom, visibility: room ? undefined : 'hidden', '--game-cast-line': `${line}px` } as CSSProperties}
    onMouseDown={(e) => e.preventDefault()} onKeyDown={(e: KeyboardEvent) => { if (e.key === ' ') e.stopPropagation(); }}>
    <button type="button" className={styles.title} aria-label={tight && !told ? `Since your turn ${count}` : undefined} data-line={none ? undefined : 'title'} data-over={none || undefined} data-long={told?.long || undefined} data-told={told || tight ? '' : undefined}
      aria-expanded={!fold.folded} aria-controls={fold.folded || none ? undefined : body} style={told ? { maxInlineSize: room!.across } : undefined} onClick={fold.onToggle}>
      {told ? <span>{told.text}</span> : <>{!tight && <span>Since your turn</span>} <span className={styles.count}>{count}</span></>}
      <TableBarIcon name="down" className={styles.arrow} />
    </button>
    {!fold.folded && !none && <div id={body} className={styles.body}>
      {more > 0 && <button type="button" className={styles.log} disabled={!log} aria-controls={log?.id} aria-expanded={log?.open} onClick={log?.onToggle}>{more} earlier, in the log</button>}
      {kept.map((g) => <div key={g.name} role="group" aria-label={g.name} style={seatTone(g.tone)}>
        <p className={styles.head}><b>{g.name}</b></p>
        {g.casts.map((cast) => {
          const { card } = cast, art = play.settings.textCards || card.faceDown ? null : card.face.art ?? card.face.image, all = words(cast);
          return <button key={cast.ids[0]} type="button" className={styles.name} data-cast-ids={cast.ids.join(' ')} data-play-id={card.id} aria-label={[cast.name, ...all].join(', ')}
            onPointerEnter={(e) => { if (e.pointerType !== 'touch') show(card, e.currentTarget); }} onPointerLeave={() => play.hover(null, null)}
            onFocus={(e) => show(card, e.currentTarget)} onBlur={() => play.hover(null, null)}>
            <PlayImg src={art} alt="" data-whole={!card.face.art || undefined} /><b data-card-reference="">{shortName(cast)}</b>
            {all.map((tag) => <small key={tag} data-bad={/^(Countered|Fizzled)$/.test(tag) || undefined}>{tag}</small>)}
          </button>;
        })}
      </div>)}
    </div>}
  </section>;
}

/** Who did what, where no name has a row of its own: each player's latest, as many as fit one line of
 * `width`, and how many more. Beside the bar, give way instead of wrapping. */
function toldShort(groups: PlayCasts['groups'], width: number, byBar: boolean) {
  const limit = (width - 29) / 7; // allow for the plate's padding and the arrow
  const kept = groups.map((g) => g.casts.length);
  const action = (cast: PlayCast) => [shortName(cast), ...words(cast)].join(' ');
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
  const width = Math.min(LIST.wide, fits ? Math.max(drawn, was?.beside ? Math.min(was.width, beside) : 0) : LIST.wide * .9);
  const over = (selector: string) => boxes(frame, selector).filter((b) => b.left - outer.left < LIST.side + width + 6).map((b) => ({ top: b.top - outer.top - 6, bottom: b.bottom - outer.top + 6 }));
  const bars = over('[data-play-prompt] > * > *');
  const foot = fits ? outer.height - LIST.side : Math.min(outer.height, hand ? hand.getBoundingClientRect().top - outer.top - RISE - 6 : outer.height);
  // A bar with no room under it is what the list stands on.
  const floor = Math.min(foot, ...bars.filter((b) => b.bottom > foot - LEAST).map((b) => b.top));
  const top = Math.max(0, ...[...over('[data-play-field] [data-play-card], [data-play-seats], [data-lower-mat] > button'), ...bars].filter((b) => b.top < floor).map((b) => b.bottom));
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
