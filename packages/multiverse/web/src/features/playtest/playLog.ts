import type { PlaytestView, Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { COUNTER_LABELS, counterLabel, PLAYER_COUNTERS } from "./playModel.ts";

type Session = PlaytestView["session"];
export type LogEntry = Session["log"][number];
export interface TurnCounts { drawn: number; lands: number; spells: number }
export interface LogTurn { turn: number; label: string; counts: TurnCounts; lines: { key: string; text: string }[] }

/** The entries of the current timeline: the session keeps undone entries for
 * redo, and each entry names the step that produced it. */
export function visibleLog(session: Session): LogEntry[] {
  return session.log.filter((entry) => entry.step <= session.frame.step);
}

const COUNTED = { draw: "drawn", land: "lands", cast: "spells" } as const;

/** The log as lines grouped by turn, oldest first, each turn with its own
 * draws, lands and spells. An entry another player could not see arrives
 * without card names and reads as a count. Game totals are the frame's
 * `stats`, which survive log trimming. */
export function logTurns(session: Session): LogTurn[] {
  const turns: LogTurn[] = [];
  visibleLog(session).forEach((entry, index) => {
    let group = turns.at(-1);
    if (!group || group.turn !== entry.turn) {
      group = { turn: entry.turn, label: entry.turn ? `Turn ${entry.turn}` : "Opening hand", counts: { drawn: 0, lands: 0, spells: 0 }, lines: [] };
      turns.push(group);
    }
    const counted = COUNTED[entry.kind as keyof typeof COUNTED];
    if (counted) group.counts[counted] += entry.count ?? entry.cards?.length ?? 1;
    group.lines.push({ key: `${entry.step}.${index}`, text: describe(session, entry) });
  });
  return turns;
}

const MAX_NAMES = 5;
function names(session: Session, entry: LogEntry): string {
  const count = entry.count ?? entry.cards?.length ?? 0;
  if (!entry.cards?.length) return count === 1 ? "a card" : `${count} cards`;
  const list = entry.cards.slice(0, MAX_NAMES).map((id) => session.cards[id]?.name ?? "a card");
  const more = entry.cards.length - list.length;
  return more > 0 ? `${list.join(", ")} and ${more} more` : list.join(", ");
}
const the = (z: Zone) => (z === "hand" ? "your hand" : z === "command" ? "the command zone" : z === "companion" ? "the companion zone" : `the ${ZONE_LABELS[z].toLowerCase()}`);
const ordinal = (n: number) => {
  const tens = n % 100, ones = n % 10;
  return `${n}${tens >= 11 && tens <= 13 ? "th" : ones === 1 ? "st" : ones === 2 ? "nd" : ones === 3 ? "rd" : "th"}`;
};
/** Where a move put its cards, from the position the server recorded. */
function into(entry: LogEntry): string {
  const to = entry.to;
  if (!to) return "";
  if (to === "library") {
    if (entry.position === "bottom") return "on the bottom of the library";
    if (entry.position === undefined || entry.position === 1) return "on top of the library";
    return `${ordinal(entry.position)} from the top of the library`;
  }
  return `${to === "battlefield" || to === "stack" ? "onto" : "into"} ${the(to)}`;
}
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export function describe(session: Session, entry: LogEntry): string {
  const cards = names(session, entry);
  const n = entry.count ?? entry.cards?.length ?? 0;
  const from = entry.from && entry.from !== entry.to ? ` from ${the(entry.from)}` : "";
  switch (entry.kind) {
    case "draw": return `Drew ${entry.cards?.length ? cards : n === 1 ? "a card" : `${n} cards`}${entry.position === "bottom" ? " from the bottom" : ""}`;
    case "mill": return `Milled ${cards}`;
    case "reveal": return `Revealed ${cards}`;
    case "look": return `Looked at the top ${n === 1 ? "card" : `${n} cards`}`;
    case "top-revealed": return entry.on ? "Started playing with the top card revealed" : "Stopped revealing the top card";
    case "land": return `Played ${cards}`;
    case "cast": return `Cast ${cards}${entry.from && entry.from !== "hand" ? from : ""}`;
    case "resolve": return `Resolved ${cards}${entry.to === "graveyard" ? " into the graveyard" : ""}`;
    case "move":
      if (entry.from === "library" && entry.to === "library") return `Put ${cards} ${into(entry)}`;
      if (entry.to === "exile") return `Exiled ${cards}${from}`;
      if (entry.to === "hand" && entry.from && entry.from !== "library") return `Returned ${cards} to your hand${from}`;
      return `Put ${cards} ${into(entry)}${from}`;
    case "token": return `Created ${cards}`;
    case "shuffle": return "Shuffled the library";
    case "face-down": return `Turned ${cards} face down`;
    case "face-up": return `Turned ${cards} face up`;
    case "counter": {
      const key = entry.name ?? "", d = entry.delta ?? 0;
      const label = Object.hasOwn(COUNTER_LABELS, key) ? counterLabel(key).toLowerCase() : key;
      return d >= 0 ? `Added ${plural(d, `${label} counter`)} to ${cards}` : `Removed ${plural(-d, `${label} counter`)} from ${cards}`;
    }
    case "proliferate":
      if (!entry.cards?.length && !entry.count) return entry.on ? "Proliferated you" : "Proliferated nothing";
      return entry.on ? `Proliferated ${cards} and you` : `Proliferated ${cards}`;
    case "player-counter": {
      const label = (PLAYER_COUNTERS.find((c) => c.key === entry.name)?.label ?? entry.name ?? "").toLowerCase();
      const d = entry.delta ?? 0;
      return d >= 0 ? `Got ${d} ${label}` : `Lost ${-d} ${label}`;
    }
    case "life": {
      const d = entry.delta ?? 0;
      return `${d >= 0 ? "Gained" : "Lost"} ${Math.abs(d)} life (${entry.value})`;
    }
    case "designation":
      return entry.name === "initiative"
        ? (entry.on ? "Took the initiative" : "Lost the initiative")
        : (entry.on ? "Became the monarch" : "Stopped being the monarch");
    case "day-night": return entry.state === "neither" ? "Cleared day and night" : `Made it ${entry.state}`;
    // Older sessions logged only the mulligan number.
    case "mulligan": return entry.count ? `Mulliganed to ${entry.count}` : "Mulliganed";
    case "keep": return entry.count ? `Kept ${entry.value}, bottomed ${cards}` : `Kept ${entry.value}`;
  }
}
