import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import { usePlay } from "@multiverse/game-ui";
import type { PlaytestView } from "../../api/client.ts";
import { Icon } from "../../ui/index.ts";
import { logRuns, logTurns, openingSummary, type LogLine, type LogTurn, type TurnCounts } from "./playLog.ts";
import { opponentsOf, printedCard } from "./playModel.ts";
import styles from "./PlaytestLog.module.css";

/** Thumbnails a folded turn shows before "+N". */
const SHOWN = 4;
const tone = (seat: number) => ({ "--seat": `var(--game-seat-${seat})` }) as CSSProperties;

const COUNTS = [["drawn", "drawn"], ["lands", "land", "lands"], ["spells", "spell", "spells"]] as const;
const countWords = (counts: TurnCounts, all = false) => COUNTS.filter(([key]) => all || counts[key] > 0)
  .map(([key, one, many = one]) => [key, counts[key], counts[key] === 1 ? one : many] as const);
function Counts({ counts, label, all }: { counts: TurnCounts; label?: string; all?: boolean }) {
  const parts = countWords(counts, all);
  if (!parts.length) return <span />;
  return <span className={styles.counts} aria-label={`${label ? `${label}: ` : ""}${parts.map(([, n, word]) => `${n} ${word}`).join(", ")}`}>
    {parts.map(([key, n, word]) => <span key={key}><b>{n}</b> {word}</span>)}
  </span>;
}

/** Pointing at a card shows it in the table's preview. */
function useTablePreview(view: PlaytestView, oracle: string) {
  const play = usePlay();
  return {
    onPointerEnter: (e: PointerEvent<HTMLElement>) => {
      const card = printedCard(view, oracle);
      if (card && e.pointerType !== "touch") play.hover(card, e.currentTarget, true);
    },
    onPointerLeave: () => play.hover(null, null),
  };
}

function Card({ view, oracle, name, bare }: { view: PlaytestView; oracle: string; name: string; bare: boolean }) {
  const hover = useTablePreview(view, oracle);
  if (bare) return <span className={styles.name} {...hover}>{name}</span>;
  const art = view.session.cards[oracle]?.image_art_crop;
  return <span className={styles.chip} {...hover}>
    {art ? <img src={art} alt="" decoding="async" loading="lazy" /> : <span className={styles.noArt} />}
    <span className={styles.chipName}>{name}</span>
  </span>;
}

function Thumb({ view, oracle, seat }: { view: PlaytestView; oracle: string; seat: number }) {
  const hover = useTablePreview(view, oracle);
  const art = view.session.cards[oracle]?.image_art_crop;
  const props = { className: styles.thumb, "data-seat": seat ? "" : undefined, style: seat ? tone(seat) : undefined, ...hover };
  return art ? <img src={art} alt="" decoding="async" loading="lazy" {...props} /> : <span {...props} />;
}

/** Other players' names in a line take their seat's colour. */
type Seats = { pattern: RegExp; seats: Map<string, number> } | null;
function Words({ text, seats }: { text: string; seats: Seats }) {
  if (!seats) return <>{text}</>;
  return <>{text.split(seats.pattern).map((piece, i) => (i % 2
    ? <span key={i} className={styles.who} style={tone(seats.seats.get(piece)!)}>{piece}</span>
    : piece))}</>;
}

/** A card the line before already showed as a chip reads as its bare name. */
function Line({ line, before, view, seats }: { line: LogLine; before: LogLine | undefined; view: PlaytestView; seats: Seats }) {
  const shown = new Set(before?.parts.flatMap((part) => (typeof part === "string" ? [] : [part.oracle])));
  return <li>{line.parts.map((part, i) => (typeof part === "string"
    ? <Words key={i} text={part} seats={seats} />
    : <Card key={i} view={view} oracle={part.oracle} name={part.name} bare={shown.has(part.oracle)} />))}</li>;
}

/** A turn is one row: folded, its label and what it played; open, its counts
 * and lines on a tile, each other player's run on their colour. */
function Turn({ turn, open, onToggle, view, seats }: { turn: LogTurn; open: boolean; onToggle: () => void; view: PlaytestView; seats: Seats }) {
  const id = useId();
  const label = turn.turn ? turn.label : "Opening";
  const played = turn.played.length > SHOWN ? turn.played.slice(0, SHOWN) : turn.played;
  const more = turn.played.length - played.length;
  const runs = open ? logRuns(view.session, turn.lines) : [];
  return (
    <section className={styles.turn} data-open={open || undefined}>
      <h3 className={styles.head}>
        <button type="button" className={styles.row} aria-expanded={open} aria-controls={id} onClick={onToggle}>
          <span className={styles.label}>{label}</span>
          {!turn.turn ? <span className={styles.summary}>{openingSummary(turn)}</span>
            : open || !played.length ? <Counts counts={turn.counts} />
            : <span className={styles.strip}>
              {played.map((p, i) => <Thumb key={i} view={view} oracle={p.oracle} seat={p.seat} />)}
              {more > 0 && <span className={styles.more}>+{more}</span>}
              <span className="visually-hidden">{countWords(turn.counts).map(([, n, word]) => `${n} ${word}`).join(", ")}</span>
            </span>}
          <Icon name="chevronDown" size={16} className={styles.chevron} />
        </button>
      </h3>
      <div id={id} className={styles.lines} hidden={!open}>
        {runs.map((run) => {
          const items = run.lines.map((line, i) => <Line key={line.key} line={line} before={run.lines[i - 1]} view={view} seats={seats} />);
          if (!run.seat) return <ol key={run.lines[0]!.key}>{items}</ol>;
          const name = opponentsOf(view)[run.seat - 1]?.name || `Opponent ${run.seat}`;
          return <div key={run.lines[0]!.key} className={styles.run} style={tone(run.seat)} role="group" aria-label={name}>
            <p className={styles.by} aria-hidden="true">{name}</p>
            <ol>{items}</ol>
          </div>;
        })}
      </div>
    </section>
  );
}

/** The log by turn, oldest first: past turns fold to a row each, the current
 * turn is open, and the game's totals stay pinned under it. Folding and run
 * grouping are presentation only; the log itself is unchanged. */
export function PlaytestLog({ view }: { view: PlaytestView }) {
  const s = view.session, stats = s.frame.stats;
  const turns = logTurns(s);
  const log = useRef<HTMLDivElement>(null);
  const size = turns.reduce((n, t) => n + t.lines.length, 0);
  // A turn the reader opened or closed keeps that; otherwise only the newest is open.
  const [toggled, setToggled] = useState<Record<string, boolean>>({});
  const keyOf = (turn: LogTurn) => `${turn.turn}-${turn.lines[0]!.key}`;
  const opponents = opponentsOf(view);
  const seats = useMemo<Seats>(() => {
    const named = opponents.map((o, i) => [o.name, i + 1] as const).filter(([name]) => name);
    if (!named.length) return null;
    const escape = (name: string) => name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const alternatives = named.map(([name]) => escape(name)).sort((a, b) => b.length - a.length).join("|");
    return { pattern: new RegExp(`(?<![\\p{L}\\p{N}])(${alternatives})(?![\\p{L}\\p{N}])`, "u"), seats: new Map(named) };
  }, [opponents.map((o) => o.name).join("\n")]);
  // Newest last: the log opens on the newest entry and follows it as entries arrive.
  useLayoutEffect(() => {
    const el = log.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [size]);
  // The log fades out under the totals while more of it lies below.
  const [below, setBelow] = useState(false);
  const measure = () => {
    const el = log.current;
    if (el) setBelow(el.scrollTop + el.clientHeight < el.scrollHeight - 1);
  };
  useLayoutEffect(measure);
  useEffect(() => {
    const el = log.current;
    if (!el) return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  // Sessions saved before game totals count from the turn they were opened in.
  const since = stats.since_turn;
  // The turn each opponent was marked out; the kill turn once all of them are.
  const defeated = opponents.map((o, i) => ({ ...o, seat: i + 1 })).filter((o) => o.defeated_turn !== null);
  const kill = opponents.length && defeated.length === opponents.length ? Math.max(...defeated.map((o) => o.defeated_turn!)) : null;
  return (
    <div className={styles.panel}>
      <div ref={log} className={styles.feed} aria-label="Action log" data-more={below || undefined} onScroll={measure}>
        {turns.map((turn, i) => {
          const key = keyOf(turn), open = toggled[key] ?? i === turns.length - 1;
          return <Turn key={key} turn={turn} open={open} view={view} seats={seats}
            onToggle={() => setToggled((t) => ({ ...t, [key]: !open }))} />;
        })}
      </div>
      {defeated.length > 0 && (
        <div className={styles.row} role="group" aria-label={kill !== null ? `Out of the game; kill turn ${kill}` : "Out of the game"}>
          <span className={styles.label} aria-hidden="true">{kill !== null ? `Kill T${kill}` : "Out"}</span>
          <span className={styles.counts}>
            {defeated.map((o) => <span key={o.seat} className={styles.who} style={tone(o.seat)}>{o.name} <b>T{o.defeated_turn}</b></span>)}
          </span>
          <span />
        </div>
      )}
      <div className={styles.row} role="group" aria-label={since ? `Game totals since turn ${since}` : "Game totals"}>
        <span className={styles.label} aria-hidden="true">{since ? `Since T${since}` : "Game"}</span>
        <Counts counts={stats} label="Game" all />
        <span />
      </div>
    </div>
  );
}
