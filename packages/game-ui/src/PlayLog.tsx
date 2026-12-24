import { useRef, useState, type PointerEvent, type ReactNode } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayCard } from './play-model.ts';
import {
  PlayImg, PlayPanel, PlayPanelCard, PlayPanelCount, PlayPanelCounts, PlayPanelDigest, PlayPanelDigestMark, PlayPanelFeed, PlayPanelGroup, PlayPanelLine, PlayPanelRow, PlayPanelRun, PlayPanelSeat,
  PlayPanelSummary, PlayPanelWords, seatTone, type PlayPanelNames,
} from './PlayPanel.tsx';
import { foldLines, isLogCard } from './log-fold.ts';
import styles from './PlayLog.module.css';

/** A card in a log line or a folded turn's strip. */
export interface PlayLogCard {
  /** The card's identity. */
  readonly key: string;
  readonly name: string;
  readonly image?: string | null | undefined;
  /** The card the table's preview shows while it is pointed at. */
  readonly preview?: (() => PlayCard | null | undefined) | undefined;
}
/** A word in a seat's colour, such as a stack object's outcome in its controller's. */
export interface PlayLogWord { readonly word: string; readonly seat: number }
/** The rest of a long list, behind a "+N" that opens it in place. */
export interface PlayLogMore { readonly more: readonly PlayLogPart[]; readonly count: number }
export type PlayLogPart = string | PlayLogCard | PlayLogWord | PlayLogMore;
export interface PlayLogLine {
  readonly key: string;
  readonly parts: readonly PlayLogPart[];
  /** The objects pointing at the line lights on the table. */
  readonly lights?: { readonly cards?: readonly string[]; readonly seats?: readonly string[] } | undefined;
  /** Its closing " ×N" counts objects new to each line, so repeats add up. */
  readonly adds?: true | undefined;
  /** The objects or seats its amount lands on, sorted: alike lines landing
   * on different copies of a card stay apart. */
  readonly on?: readonly string[] | undefined;
  /** What it came to in at most two phrases, faint after the line. */
  readonly digest?: string | undefined;
  /** What it caused, in order: the line opens to these, collapsed at first. */
  readonly details?: readonly PlayLogLine[] | undefined;
}
/** Called with a line its `lights` while it is pointed at, and null after. */
type Light = ((line: PlayLogLine | null) => void) | undefined;
/** One player's consecutive lines: seat 0 is yours, unnamed unless given a
 * name (after another seat's run); another seat's run is named once, on its colour. */
export interface PlayLogRun { readonly seat: number; readonly name: string; readonly lines: readonly PlayLogLine[] }
export interface PlayLogCounts { readonly drawn: number; readonly lands: number; readonly spells: number }
export interface PlayLogTurn {
  /** Stable while the turn grows, so a group the reader folded stays folded. */
  readonly key: string;
  readonly label: string;
  /** An opening's one phrase, in place of counts. */
  readonly summary?: string | undefined;
  readonly counts: PlayLogCounts;
  /** The lands and spells the turn put on the table, in order, by seat. */
  readonly played: readonly { readonly card: PlayLogCard; readonly seat: number }[];
  /** The turn's lines by run, built when the group opens. */
  readonly runs: () => readonly PlayLogRun[];
  /** A round in place of lines: each player's turn in it, folded alike. */
  readonly turns?: readonly PlayLogTurn[] | undefined;
}
/** Which groups and lines the reader opened or closed, by key. */
interface Folds { readonly open: (key: string, fallback: boolean) => boolean; readonly toggle: (key: string, open: boolean) => void }

/** Thumbnails a folded turn shows before "+N". */
const SHOWN = 4;
/** Details an open line shows before "Show N more". */
const DETAILS = 8;
/** Focus follows a button that gave way to what it opened. */
const land = (el: HTMLElement | null) => el?.focus({ preventScroll: true });

const COUNTS = [['drawn', 'drawn'], ['lands', 'land', 'lands'], ['spells', 'spell', 'spells']] as const;
const countWords = (counts: PlayLogCounts, all = false) => COUNTS.filter(([key]) => all || counts[key] > 0)
  .map(([key, one, many = one]) => [key, counts[key], counts[key] === 1 ? one : many] as const);
function Counts({ counts, label, all }: { counts: PlayLogCounts; label?: string; all?: boolean }) {
  const parts = countWords(counts, all);
  if (!parts.length) return <span />;
  return <PlayPanelCounts aria-label={`${label ? `${label}: ` : ''}${parts.map(([, n, word]) => `${n} ${word}`).join(', ')}`}>
    {parts.map(([key, n, word]) => <PlayPanelCount key={key} count={n} word={word} />)}
  </PlayPanelCounts>;
}

/** Pointing at a card shows it in the table's preview. */
function useTablePreview(card: PlayLogCard) {
  const play = usePlay();
  const missed = useRef(false);
  const enter = (e: PointerEvent<HTMLElement>) => {
    const shown = e.pointerType !== 'touch' && card.preview?.();
    missed.current = !!shown && play.yields(e.currentTarget);
    if (shown && !missed.current) play.hover(shown, e.currentTarget, true);
  };
  return {
    // The preview's id on its name keeps the preview through table updates.
    'data-play-id': card.preview?.()?.id,
    onPointerEnter: enter,
    onPointerMove: (e: PointerEvent<HTMLElement>) => { if (missed.current) enter(e); },
    onPointerLeave: (e: PointerEvent<HTMLElement>) => { missed.current = false; if (!play.yields(e.currentTarget)) play.hover(null, null); },
  };
}

function Card({ card }: { card: PlayLogCard }) {
  const hover = useTablePreview(card);
  return <PlayPanelCard name={card.name} image={card.image} {...hover} />;
}

function Thumb({ card, seat, onError }: { card: PlayLogCard; seat: number; onError: () => void }) {
  const hover = useTablePreview(card);
  return <PlayImg src={card.image} alt="" decoding="async" loading="lazy" className={styles.thumb} data-seat={seat ? '' : undefined} style={seat ? seatTone(seat) : undefined} onError={onError} {...hover} />;
}

/** Brackets, counts and punctuation that read with the chip beside them: an
 * opener before it, a count (" ×2"), closers, stops and a "·" separator after
 * it. A chip is one box the line may break around, even beside a no-break
 * space; plain text never breaks inside "(name)". The two sets share no
 * character, so one string's glued head and tail never overlap. */
const OPENS = /[([{]+$/u, CLOSES = /^(?: ×\d+)?[)\]},.;:!?]*(?:\u00a0·)?/u;
const glued = (part: PlayLogPart | undefined, by: RegExp) => (typeof part === 'string' ? part.match(by)?.[0] ?? '' : '');

/** Every card a line names is a chip, which never wraps away from the
 * brackets, count and stops around it ("(Lier)", "Bears ×2,"), nor from the
 * `tail` after the line's last chip. */
function Words({ parts, names, tail }: { parts: readonly PlayLogPart[]; names: PlayPanelNames | null; tail?: ReactNode }) {
  const [all, setAll] = useState(false);
  const last = parts.length - 1, chipLast = isLogCard(parts[last]);
  return <>{parts.map((part, i) => {
    if (typeof part === 'string') {
      const text = part.slice(isLogCard(parts[i - 1]) ? glued(part, CLOSES).length : 0, part.length - (isLogCard(parts[i + 1]) ? glued(part, OPENS).length : 0));
      return text && <PlayPanelWords key={i} text={text} names={names} />;
    }
    if ('word' in part) return <PlayPanelSeat key={i} seat={part.seat}>{part.word}</PlayPanelSeat>;
    if ('more' in part) {
      return all ? <span key={i} ref={land} tabIndex={-1} className={styles.shown}><Words parts={part.more} names={names} /></span>
        : <button key={i} type="button" className={styles.more} aria-label={`Show ${part.count} more`} onClick={() => setAll(true)}>+{part.count}</button>;
    }
    const open = glued(parts[i - 1], OPENS), close = glued(parts[i + 1], CLOSES), end = i === last ? tail : null;
    return open || close || end ? <span key={i} className={styles.keep} data-open={open || undefined} data-stop={/^[)\]},.;:!?]/u.test(close) || undefined}>{open}<Card card={part} />{close}{end}</span> : <Card key={i} card={part} />;
  })}{!chipLast && tail}</>;
}

function Line({ line, names, light, folds }: { line: PlayLogLine; names: PlayPanelNames | null; light: Light; folds: Folds }) {
  const open = !!line.details && folds.open(line.key, false);
  const lit = light && line.lights ? { onPointerEnter: () => light(line), onPointerLeave: () => light(null) } : {};
  return <PlayPanelLine {...lit} open={open} onToggle={() => folds.toggle(line.key, !open)}
    details={line.details && (() => <Details lines={line.details!} names={names} light={light} lit={line} />)}>
    <Words parts={line.parts} names={names} tail={line.digest && <PlayPanelDigestMark />} />
    {line.digest && <PlayPanelDigest><PlayPanelWords text={line.digest} names={names} /></PlayPanelDigest>}
  </PlayPanelLine>;
}
/** An open line's consequences. Pointing at one lights its own cards; off it, the line's (`lit`) again. */
function Details({ lines, names, light, lit }: { lines: readonly PlayLogLine[]; names: PlayPanelNames | null; light: Light; lit: PlayLogLine }) {
  const [all, setAll] = useState(false);
  const folded = foldLines(lines), more = all || folded.length <= DETAILS ? 0 : folded.length - DETAILS;
  return <>
    {folded.slice(0, folded.length - more).map((line, i) => <li key={line.key} {...(all && i === DETAILS ? { ref: land, tabIndex: -1, className: styles.shown } : {})}
      {...(light && line.lights ? { onPointerEnter: () => light(line), onPointerLeave: () => light(lit.lights ? lit : null) } : {})}>
      <Words parts={line.parts} names={names} />
    </li>)}
    {more > 0 && <li><button type="button" className={styles.more} onClick={() => setAll(true)}>Show {more} more</button></li>}
  </>;
}

/** A turn is one row: folded, its label and what it played; open, its counts
 * and lines on a tile, each other player's run on their colour. A round opens
 * to its players' turns, the newest open. */
function Turn({ turn, open, folds, names, light }: { turn: PlayLogTurn; open: boolean; folds: Folds; names: PlayPanelNames | null; light: Light }) {
  // Only prints that load show as thumbnails; with none, the counts say what the turn did.
  const [failed, setFailed] = useState<readonly string[]>([]);
  const played = turn.played.filter((p) => p.card.image && !failed.includes(p.card.image)).slice(0, SHOWN);
  const more = turn.played.length - played.length;
  const runs = open && !turn.turns ? turn.runs() : [];
  const inner = open ? turn.turns ?? [] : [];
  return (
    <PlayPanelGroup label={turn.label} open={open} onToggle={() => folds.toggle(turn.key, !open)}
      summary={turn.summary !== undefined ? <PlayPanelSummary>{turn.summary}</PlayPanelSummary>
        : open || !played.length ? <Counts counts={turn.counts} />
        : <span className={styles.strip}>
          {played.map((p, i) => <Thumb key={i} card={p.card} seat={p.seat} onError={() => setFailed((was) => [...was, p.card.image!])} />)}
          {more > 0 && <span className={styles.more}>+{more}</span>}
          <span className={styles.hidden}>{countWords(turn.counts).map(([, n, word]) => `${n} ${word}`).join(', ')}</span>
        </span>}>
      {inner.map((t, i) => <Turn key={t.key} turn={t} open={folds.open(t.key, i === inner.length - 1)} folds={folds} names={names} light={light} />)}
      {runs.map((run) => {
        const lines = foldLines(run.lines);
        const items = lines.map((line) => <Line key={line.key} line={line} names={names} light={light} folds={folds} />);
        if (!run.seat && !run.name) return <ol key={lines[0]!.key}>{items}</ol>;
        return <PlayPanelRun key={lines[0]!.key} seat={run.seat} name={run.name}><ol>{items}</ol></PlayPanelRun>;
      })}
    </PlayPanelGroup>
  );
}

/** The table's log on its side panel, shared by the playtester and the live
 * game: turns oldest first, past turns folded to a row each and the newest
 * open; the players out of the game and the totals stay pinned below. A turn
 * the reader opened or closed keeps that. Hosts shape every word. */
export function PlayLog({ turns, names, follow, empty, out, totals, onLight }: {
  readonly turns: readonly PlayLogTurn[];
  /** Players' names to colour in the lines' text. */
  readonly names: PlayPanelNames | null;
  /** Changes whenever lines are added: the feed keeps to the newest. */
  readonly follow: unknown;
  /** A short label while there are no turns. */
  readonly empty?: string | undefined;
  readonly out?: { readonly label: string; readonly 'aria-label': string; readonly seats: readonly { readonly seat: number; readonly name: string; readonly turn: number }[] } | undefined;
  readonly totals: { readonly label: string; readonly 'aria-label': string; readonly counts: PlayLogCounts };
  /** A line with `lights` is pointed at (null: no longer). */
  readonly onLight?: Light;
}) {
  const [toggled, setToggled] = useState<Record<string, boolean>>({});
  const folds: Folds = { open: (key, fallback) => toggled[key] ?? fallback, toggle: (key, open) => setToggled((t) => ({ ...t, [key]: open })) };
  return (
    <PlayPanel>
      {/* Newest last: the log opens on the newest entry and follows it as entries arrive. */}
      <PlayPanelFeed label="Action log" follow={follow}>
        {!turns.length && empty && <p className={styles.empty}>{empty}</p>}
        {turns.map((turn, i) => <Turn key={turn.key} turn={turn} open={folds.open(turn.key, i === turns.length - 1)} folds={folds} names={names} light={onLight} />)}
      </PlayPanelFeed>
      {out && out.seats.length > 0 && (
        <PlayPanelRow label={out.label} aria-label={out['aria-label']}>
          <PlayPanelCounts>
            {out.seats.map((o) => <PlayPanelSeat key={o.seat} seat={o.seat}>{o.name} <b>T{o.turn}</b></PlayPanelSeat>)}
          </PlayPanelCounts>
        </PlayPanelRow>
      )}
      <PlayPanelRow label={totals.label} aria-label={totals['aria-label']}>
        <Counts counts={totals.counts} label="Game" all />
      </PlayPanelRow>
    </PlayPanel>
  );
}
