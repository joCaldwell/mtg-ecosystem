import { useMemo, useState, type PointerEvent } from "react";
import {
  PlayPanel, PlayPanelCard, PlayPanelCount, PlayPanelCounts, PlayPanelFeed, PlayPanelGroup, PlayPanelRow, PlayPanelRun, PlayPanelSeat,
  PlayPanelSummary, PlayPanelWords, panelNames, seatTone, usePlay, type PlayPanelNames,
} from "@multiverse/game-ui";
import type { PlaytestView } from "../../api/client.ts";
import { logRuns, logTurns, openingSummary, type LogLine, type LogTurn, type TurnCounts } from "./playLog.ts";
import { opponentsOf, printedCard } from "./playModel.ts";
import styles from "./PlaytestLog.module.css";

/** Thumbnails a folded turn shows before "+N". */
const SHOWN = 4;

const COUNTS = [["drawn", "drawn"], ["lands", "land", "lands"], ["spells", "spell", "spells"]] as const;
const countWords = (counts: TurnCounts, all = false) => COUNTS.filter(([key]) => all || counts[key] > 0)
  .map(([key, one, many = one]) => [key, counts[key], counts[key] === 1 ? one : many] as const);
function Counts({ counts, label, all }: { counts: TurnCounts; label?: string; all?: boolean }) {
  const parts = countWords(counts, all);
  if (!parts.length) return <span />;
  return <PlayPanelCounts aria-label={`${label ? `${label}: ` : ""}${parts.map(([, n, word]) => `${n} ${word}`).join(", ")}`}>
    {parts.map(([key, n, word]) => <PlayPanelCount key={key} count={n} word={word} />)}
  </PlayPanelCounts>;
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
  return <PlayPanelCard name={name} image={view.session.cards[oracle]?.image_art_crop} bare={bare} {...hover} />;
}

function Thumb({ view, oracle, seat }: { view: PlaytestView; oracle: string; seat: number }) {
  const hover = useTablePreview(view, oracle);
  const art = view.session.cards[oracle]?.image_art_crop;
  const props = { className: styles.thumb, "data-seat": seat ? "" : undefined, style: seat ? seatTone(seat) : undefined, ...hover };
  return art ? <img src={art} alt="" decoding="async" loading="lazy" {...props} /> : <span {...props} />;
}

/** A card the line before already showed as a chip reads as its bare name. */
function Line({ line, before, view, seats }: { line: LogLine; before: LogLine | undefined; view: PlaytestView; seats: PlayPanelNames | null }) {
  const shown = new Set(before?.parts.flatMap((part) => (typeof part === "string" ? [] : [part.oracle])));
  return <li>{line.parts.map((part, i) => (typeof part === "string"
    ? <PlayPanelWords key={i} text={part} names={seats} />
    : <Card key={i} view={view} oracle={part.oracle} name={part.name} bare={shown.has(part.oracle)} />))}</li>;
}

/** A turn is one row: folded, its label and what it played; open, its counts
 * and lines on a tile, each other player's run on their colour. */
function Turn({ turn, open, onToggle, view, seats }: { turn: LogTurn; open: boolean; onToggle: () => void; view: PlaytestView; seats: PlayPanelNames | null }) {
  const played = turn.played.length > SHOWN ? turn.played.slice(0, SHOWN) : turn.played;
  const more = turn.played.length - played.length;
  const runs = open ? logRuns(view.session, turn.lines) : [];
  return (
    <PlayPanelGroup label={turn.turn ? turn.label : "Opening"} open={open} onToggle={onToggle}
      summary={!turn.turn ? <PlayPanelSummary>{openingSummary(turn)}</PlayPanelSummary>
        : open || !played.length ? <Counts counts={turn.counts} />
        : <span className={styles.strip}>
          {played.map((p, i) => <Thumb key={i} view={view} oracle={p.oracle} seat={p.seat} />)}
          {more > 0 && <span className={styles.more}>+{more}</span>}
          <span className="visually-hidden">{countWords(turn.counts).map(([, n, word]) => `${n} ${word}`).join(", ")}</span>
        </span>}>
      {runs.map((run) => {
        const items = run.lines.map((line, i) => <Line key={line.key} line={line} before={run.lines[i - 1]} view={view} seats={seats} />);
        if (!run.seat) return <ol key={run.lines[0]!.key}>{items}</ol>;
        const name = opponentsOf(view)[run.seat - 1]?.name || `Opponent ${run.seat}`;
        return <PlayPanelRun key={run.lines[0]!.key} seat={run.seat} name={name}><ol>{items}</ol></PlayPanelRun>;
      })}
    </PlayPanelGroup>
  );
}

/** The log by turn, oldest first: past turns fold to a row each, the current
 * turn is open, and the game's totals stay pinned under it. Folding and run
 * grouping are presentation only; the log itself is unchanged. */
export function PlaytestLog({ view }: { view: PlaytestView }) {
  const s = view.session, stats = s.frame.stats;
  const turns = logTurns(s);
  const size = turns.reduce((n, t) => n + t.lines.length, 0);
  // A turn the reader opened or closed keeps that; otherwise only the newest is open.
  const [toggled, setToggled] = useState<Record<string, boolean>>({});
  const keyOf = (turn: LogTurn) => `${turn.turn}-${turn.lines[0]!.key}`;
  const opponents = opponentsOf(view);
  // Other players' names in a line take their seat's colour.
  const seats = useMemo(() => panelNames(opponents.map((o, i) => [o.name, i + 1] as const)), [opponents.map((o) => o.name).join("\n")]);
  // Sessions saved before game totals count from the turn they were opened in.
  const since = stats.since_turn;
  // The turn each opponent was marked out; the kill turn once all of them are.
  const defeated = opponents.map((o, i) => ({ ...o, seat: i + 1 })).filter((o) => o.defeated_turn !== null);
  const kill = opponents.length && defeated.length === opponents.length ? Math.max(...defeated.map((o) => o.defeated_turn!)) : null;
  return (
    <PlayPanel>
      {/* Newest last: the log opens on the newest entry and follows it as entries arrive. */}
      <PlayPanelFeed label="Action log" follow={size}>
        {turns.map((turn, i) => {
          const key = keyOf(turn), open = toggled[key] ?? i === turns.length - 1;
          return <Turn key={key} turn={turn} open={open} view={view} seats={seats}
            onToggle={() => setToggled((t) => ({ ...t, [key]: !open }))} />;
        })}
      </PlayPanelFeed>
      {defeated.length > 0 && (
        <PlayPanelRow label={kill !== null ? `Kill T${kill}` : "Out"} aria-label={kill !== null ? `Out of the game; kill turn ${kill}` : "Out of the game"}>
          <PlayPanelCounts>
            {defeated.map((o) => <PlayPanelSeat key={o.seat} seat={o.seat}>{o.name} <b>T{o.defeated_turn}</b></PlayPanelSeat>)}
          </PlayPanelCounts>
        </PlayPanelRow>
      )}
      <PlayPanelRow label={since ? `Since T${since}` : "Game"} aria-label={since ? `Game totals since turn ${since}` : "Game totals"}>
        <Counts counts={stats} label="Game" all />
      </PlayPanelRow>
    </PlayPanel>
  );
}
