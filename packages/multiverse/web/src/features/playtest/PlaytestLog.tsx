import { useMemo } from "react";
import { PlayLog, panelNames, type PlayLogCard, type PlayLogLine, type PlayLogTurn } from "@multiverse/game-ui";
import type { PlaytestView } from "../../api/client.ts";
import { lineText, listedCards, logRuns, logTurns, openingSummary, type LogLine, type LogPart } from "./playLog.ts";
import { opponentsOf, printedCard } from "./playModel.ts";

/** A card by its oracle id, with its full print and the table's preview. */
export function logCard(view: PlaytestView, oracle: string, name: string): PlayLogCard {
  return { key: oracle, name, image: view.session.cards[oracle]?.image_normal, preview: () => printedCard(view, oracle) };
}
const part = (view: PlaytestView) => (p: LogPart) => (typeof p === "string" ? p : logCard(view, p.oracle, p.name));
const SHOWN = 5;
/** An entry of several cards opens to them, naming the first two beside it. */
function logLine(view: PlaytestView, line: LogLine): PlayLogLine {
  const listed = listedCards(view.session, line);
  if (!listed) return { key: line.key, parts: line.parts.map(part(view)) };
  const list = (cards: typeof listed.cards): LogPart[] => cards.flatMap(({ card, n }, i) => [...(i ? [", "] : []), card, ...(n > 1 ? [` ×${n}`] : [])]);
  const count = (cards: typeof listed.cards) => cards.reduce((sum, { n }) => sum + n, 0);
  const { cards } = listed, named = cards.slice(0, 2), rest = count(cards.slice(2)), more = cards.slice(SHOWN);
  return {
    key: line.key, parts: listed.head.map(part(view)), digest: `${lineText(list(named))}${rest ? ` and ${rest} more` : ""}`,
    details: [{ key: `${line.key}.cards`, parts: [...list(cards.slice(0, SHOWN)).map(part(view)),
      ...(more.length ? [", ", { more: list(more).map(part(view)), count: count(more) }] : [])] }],
  };
}

/** The log on game-ui's shared panel (PlayLog), shaped from the session's log
 * by turn. Folding and run grouping are presentation only; the log itself is
 * unchanged. */
export function PlaytestLog({ view }: { view: PlaytestView }) {
  const s = view.session, stats = s.frame.stats;
  const opponents = opponentsOf(view);
  const name = (seat: number) => opponents[seat - 1]?.name || `Opponent ${seat}`;
  const shaped = logTurns(s);
  const turns = shaped.map((turn): PlayLogTurn => ({
    key: `${turn.turn}-${turn.lines[0]!.key}`,
    label: turn.turn ? turn.label : "Opening",
    ...(turn.turn ? {} : { summary: openingSummary(turn) }),
    counts: turn.counts,
    played: turn.played.map((p) => ({ card: logCard(view, p.oracle, s.cards[p.oracle]?.name ?? ""), seat: p.seat })),
    runs: () => logRuns(s, turn.lines).map((run) => ({
      seat: run.seat, name: run.seat ? name(run.seat) : "",
      lines: run.lines.map((line) => logLine(view, line)),
    })),
  }));
  const size = shaped.reduce((n, t) => n + t.lines.length, 0);
  // Other players' names in a line take their seat's colour.
  const seats = useMemo(() => panelNames(opponents.map((o, i) => [o.name, i + 1] as const)), [opponents.map((o) => o.name).join("\n")]);
  // Sessions saved before game totals count from the turn they were opened in.
  const since = stats.since_turn;
  // The turn each opponent was marked out; the kill turn once all of them are.
  const defeated = opponents.map((o, i) => ({ ...o, seat: i + 1 })).filter((o) => o.defeated_turn !== null);
  const kill = opponents.length && defeated.length === opponents.length ? Math.max(...defeated.map((o) => o.defeated_turn!)) : null;
  return <PlayLog turns={turns} names={seats} follow={size}
    out={{ label: kill !== null ? `Kill T${kill}` : "Out", "aria-label": kill !== null ? `Out of the game; kill turn ${kill}` : "Out of the game",
      seats: defeated.map((o) => ({ seat: o.seat, name: o.name, turn: o.defeated_turn! })) }}
    totals={{ label: since ? `Since T${since}` : "Game", "aria-label": since ? `Game totals since turn ${since}` : "Game totals", counts: stats }} />;
}
