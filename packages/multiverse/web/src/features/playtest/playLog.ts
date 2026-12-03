import type { PlaytestView, Zone } from "../../api/client.ts";
import { ZONE_LABELS } from "../../domain/table.ts";
import { counterLabel, PLAYER_COUNTERS } from "./playModel.ts";

type Session = PlaytestView["session"];
export type LogEntry = Session["log"][number];
export interface LogTurn { turn: number; label: string; lines: { key: string; text: string }[] }
export interface TurnStats { drawn: number; lands: number; spells: number }

/** The entries of the current timeline: the session keeps undone entries for
 * redo, and each entry names the step that produced it. */
export function visibleLog(session: Session): LogEntry[] {
  return session.log.filter((entry) => entry.step <= session.frame.step);
}

/** The log as lines grouped by turn, oldest first. An entry another player
 * could not see arrives without card names and reads as a count. */
export function logTurns(session: Session): LogTurn[] {
  const turns: LogTurn[] = [];
  visibleLog(session).forEach((entry, index) => {
    let group = turns.at(-1);
    if (!group || group.turn !== entry.turn) {
      group = { turn: entry.turn, label: entry.turn ? `Turn ${entry.turn}` : "Opening hand", lines: [] };
      turns.push(group);
    }
    group.lines.push({ key: `${entry.step}.${index}`, text: describe(session, entry) });
  });
  return turns;
}

/** Cards drawn, lands played and spells cast this turn and in the whole game. */
export function turnStats(session: Session): { turn: TurnStats; total: TurnStats } {
  const turn = { drawn: 0, lands: 0, spells: 0 }, total = { drawn: 0, lands: 0, spells: 0 };
  for (const entry of visibleLog(session)) {
    const key = entry.kind === "draw" ? "drawn" : entry.kind === "land" ? "lands" : entry.kind === "cast" ? "spells" : null;
    if (!key) continue;
    const n = entry.count ?? entry.cards?.length ?? 1;
    total[key] += n;
    if (entry.turn === session.frame.turn) turn[key] += n;
  }
  return { turn, total };
}

const MAX_NAMES = 5;
function names(session: Session, entry: LogEntry): string {
  const count = entry.count ?? entry.cards?.length ?? 0;
  if (!entry.cards?.length) return count === 1 ? "a card" : `${count} cards`;
  const list = entry.cards.slice(0, MAX_NAMES).map((id) => session.cards[id]?.name ?? "a card");
  const more = entry.cards.length - list.length;
  return more > 0 ? `${list.join(", ")} and ${more} more` : list.join(", ");
}
const zone = (z: Zone | undefined) => (z ? ZONE_LABELS[z].toLowerCase() : "");
function where(entry: LogEntry): string {
  if (entry.to !== "library") return zone(entry.to);
  if (entry.position === "bottom") return "the bottom of the library";
  if (entry.position === undefined || entry.position === 1) return "the top of the library";
  return `library position ${entry.position} from the top`;
}
const signed = (n: number) => (n > 0 ? `+${n}` : n < 0 ? `−${-n}` : "0");

export function describe(session: Session, entry: LogEntry): string {
  const cards = names(session, entry);
  const n = entry.count ?? entry.cards?.length ?? 0;
  switch (entry.kind) {
    case "draw": return `Drew ${entry.cards?.length ? cards : n === 1 ? "a card" : `${n} cards`}`;
    case "mill": return `Milled ${cards}`;
    case "reveal": return `Revealed ${cards}`;
    case "look": return `Looked at the top ${n === 1 ? "card" : `${n} cards`}`;
    case "top-revealed": return entry.on ? "Playing with the top card revealed" : "Stopped revealing the top card";
    case "land": return `Played ${cards}`;
    case "cast": return `Cast ${cards}`;
    case "move": return `${cards}: ${zone(entry.from)} to ${where(entry)}`;
    case "token": return `Created ${cards}`;
    case "shuffle": return "Shuffled the library";
    case "face-down": return `Turned ${cards} face down`;
    case "face-up": return `Turned ${cards} face up`;
    case "counter": {
      const d = entry.delta ?? 0, label = counterLabel(entry.name ?? "");
      return `${signed(d)} ${label} on ${cards}`;
    }
    case "proliferate": return entry.on ? `Proliferated ${cards} and you` : `Proliferated ${cards}`;
    case "player-counter": {
      const label = PLAYER_COUNTERS.find((c) => c.key === entry.name)?.label ?? entry.name ?? "";
      return `${label} ${signed(entry.delta ?? 0)}`;
    }
    case "life": return `Life ${entry.value} (${signed(entry.delta ?? 0)})`;
    case "designation":
      return entry.name === "initiative"
        ? (entry.on ? "Took the initiative" : "Lost the initiative")
        : (entry.on ? "Became the monarch" : "No longer the monarch");
    case "day-night": return entry.state === "neither" ? "Day and night cleared" : `It became ${entry.state}`;
    case "mulligan": return `Mulligan ${entry.value}`;
    case "keep": return entry.count ? `Kept ${entry.value}, bottomed ${cards}` : `Kept ${entry.value}`;
  }
}
