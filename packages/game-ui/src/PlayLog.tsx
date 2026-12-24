import { useState, type ReactNode } from 'react';
import type { PlayCard } from './play-model.ts';
import {
  PlayPanel, PlayPanelCounts, PlayPanelDigest, PlayPanelDigestMark, PlayPanelFeed, PlayPanelGroup, PlayPanelLine, PlayPanelRow, PlayPanelRun, PlayPanelSeat,
  PlayPanelWords, PlayReference, type PlayPanelNames,
} from './PlayPanel.tsx';
import { foldLines, isLogCard } from './log-fold.ts';
import styles from './PlayLog.module.css';

/** A card in a log line or a reveal. */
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
  /** The stack object, only when its cast or resolution can be identified. */
  readonly cast?: string | undefined;
  readonly resolved?: string | undefined;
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
export interface PlayLogTurn {
  /** Stable while the turn grows, so a group the reader folded stays folded. */
  readonly key: string;
  readonly label: string;
  readonly seat?: number | undefined;
  /** The turn's lines by run, built when the group opens. */
  readonly runs: () => readonly PlayLogRun[];
  /** A round in place of lines: each player's turn in it, folded alike. */
  readonly turns?: readonly PlayLogTurn[] | undefined;
}
/** Which groups and lines the reader opened or closed, by key. */
interface Folds { readonly open: (key: string, fallback: boolean) => boolean; readonly toggle: (key: string, open: boolean) => void }

/** Details an open line shows before "Show N more". */
const DETAILS = 8;
/** Focus follows a button that gave way to what it opened. */
const land = (el: HTMLElement | null) => el?.focus({ preventScroll: true });

function Words({ parts, names, tail }: { parts: readonly PlayLogPart[]; names: PlayPanelNames | null; tail?: ReactNode }) {
  const [all, setAll] = useState(false);
  return <>{parts.map((part, i) => {
    if (typeof part === 'string') return <PlayPanelWords key={i} text={part} names={names} />;
    if ('word' in part) return <PlayPanelSeat key={i} seat={part.seat}>{part.word}</PlayPanelSeat>;
    if ('more' in part) {
      return all ? <span key={i} ref={land} tabIndex={-1} className={styles.shown}><Words parts={part.more} names={names} /></span>
        : <button key={i} type="button" className={styles.more} aria-label={`Show ${part.count} more`} onClick={() => setAll(true)}>+{part.count}</button>;
    }
    return <PlayReference key={i} card={part.preview?.()}>{part.name}</PlayReference>;
  })}{tail}</>;
}

interface LineProps {
  line: PlayLogLine;
  names: PlayPanelNames | null;
  light: Light;
  folds: Folds;
  reply?: boolean;
  resolution?: PlayLogLine | undefined;
}

/** A short verb column aligns routine actions. Other sentences keep the full width. */
function Line({ line, names, light, folds, reply, resolution }: LineProps) {
  const open = !!line.details && folds.open(line.key, false);
  const lit = light && line.lights ? { onPointerEnter: () => light(line), onPointerLeave: () => light(null) } : {};
  const [first, ...rest] = line.parts;
  const verb = typeof first === 'string' && /^(Drew|Played|Cast) /.exec(first)?.[1];
  const parts = verb && typeof first === 'string' ? [first.slice(verb.length + 1), ...rest] : line.parts;
  return <PlayPanelLine {...lit} open={open} onToggle={() => folds.toggle(line.key, !open)}
    details={line.details && (() => <Details lines={line.details!} names={names} light={light} lit={line} />)}>
    <span className={verb && !reply ? styles.action : undefined}>
      {verb && <><span className={reply ? undefined : styles.verb}>{reply ? verb.toLowerCase() : verb}</span>{' '}</>}
      <Words parts={parts} names={names} tail={line.digest && <PlayPanelDigestMark />} />
      {line.digest && <PlayPanelDigest><PlayPanelWords text={line.digest} names={names} /></PlayPanelDigest>}
    </span>
    {resolution && <ol className={styles.resolution} data-reply={reply || undefined}>
      <Line line={resolution} names={names} light={light} folds={folds} />
    </ol>}
  </PlayPanelLine>;
}

/** Combine only adjacent, matching spells. Intervening replies retain their place. */
function paired(lines: readonly PlayLogLine[]) {
  const rows: { line: PlayLogLine; resolution?: PlayLogLine }[] = [];
  for (const line of lines) {
    const prior = rows.at(-1), [first, second, third, ...tail] = line.parts;
    const prefix = first === 'Resolved ' && isLogCard(second);
    const suffix = isLogCard(first) && second === ' ' && typeof third === 'object' && 'word' in third && third.word === 'resolved';
    if (line.resolved && prior?.line.cast === line.resolved && !prior.line.details && !prior.resolution && (prefix || suffix)) {
      prior.resolution = { ...line, parts: ['Resolved', ...(prefix ? line.parts.slice(2) : tail)] };
    } else rows.push({ line });
  }
  return rows;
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

function Turn({ turn, open, folds, names, light }: { turn: PlayLogTurn; open: boolean; folds: Folds; names: PlayPanelNames | null; light: Light }) {
  const runs = open && !turn.turns ? turn.runs() : [];
  const inner = open ? turn.turns ?? [] : [];
  return (
    <PlayPanelGroup label={turn.label} seat={turn.seat} open={open} onToggle={() => folds.toggle(turn.key, !open)}>
      {inner.map((t, i) => <Turn key={t.key} turn={t} open={folds.open(t.key, i === inner.length - 1)} folds={folds} names={names} light={light} />)}
      {runs.map((run) => {
        const lines = foldLines(run.lines);
        const items = paired(lines).map(({ line, resolution }) => <Line key={line.key} line={line} resolution={resolution}
          names={names} light={light} folds={folds} reply={!!run.name} />);
        if (!run.name) return <ol className={styles.entries} key={lines[0]!.key}>{items}</ol>;
        return <PlayPanelRun key={lines[0]!.key} seat={run.seat} name={run.name}><ol className={styles.replies}>{items}</ol></PlayPanelRun>;
      })}
    </PlayPanelGroup>
  );
}

/** The table's log on its side panel, shared by the playtester and the live
 * game: turns oldest first, past turns folded to a row each and the newest
 * open; the players out of the game stay pinned below. A turn
 * the reader opened or closed keeps that. Hosts shape every word. */
export function PlayLog({ turns, names, follow, empty, out, since, onLight }: {
  readonly turns: readonly PlayLogTurn[];
  /** Players' names to colour in the lines' text. */
  readonly names: PlayPanelNames | null;
  /** Changes whenever lines are added: the feed keeps to the newest. */
  readonly follow: unknown;
  /** A short label while there are no turns. */
  readonly empty?: string | undefined;
  readonly out?: { readonly label: string; readonly 'aria-label': string; readonly seats: readonly { readonly seat: number; readonly name: string; readonly turn: number }[] } | undefined;
  readonly since?: string | null;
  /** A line with `lights` is pointed at (null: no longer). */
  readonly onLight?: Light;
}) {
  const [toggled, setToggled] = useState<Record<string, boolean>>({});
  const folds: Folds = { open: (key, fallback) => toggled[key] ?? fallback, toggle: (key, open) => setToggled((t) => ({ ...t, [key]: open })) };
  return (
    <PlayPanel>
      {/* Newest last: the log opens on the newest entry and follows it as entries arrive. */}
      <PlayPanelFeed label="Action log" follow={follow}>
        {since && <p className={styles.empty}>{since}</p>}
        {!turns.length && !since && empty && <p className={styles.empty}>{empty}</p>}
        {turns.map((turn, i) => <Turn key={turn.key} turn={turn} open={folds.open(turn.key, i === turns.length - 1)} folds={folds} names={names} light={onLight} />)}
      </PlayPanelFeed>
      {out && out.seats.length > 0 && (
        <PlayPanelRow label={out.label} aria-label={out['aria-label']}>
          <PlayPanelCounts>
            {out.seats.map((o) => <PlayPanelSeat key={o.seat} seat={o.seat}>{o.name} <b>T{o.turn}</b></PlayPanelSeat>)}
          </PlayPanelCounts>
        </PlayPanelRow>
      )}
    </PlayPanel>
  );
}
