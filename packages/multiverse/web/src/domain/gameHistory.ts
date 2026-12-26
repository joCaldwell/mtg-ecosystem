import type { GameHistoryItem } from "../api/client.ts";
import { calendarDaysAgo } from "./time.ts";

export type GameResult = "Won" | "Lost" | "Draw" | "Ended";
const RESULTS = { won: "Won", lost: "Lost", draw: "Draw" } as const;
/** What a game meant for the reader. Without a result it just ended. */
export const gameResult = ({ result }: Pick<GameHistoryItem, "result">): GameResult => result ? RESULTS[result] : "Ended";
/** What an outcome means for whoever sat in a seat to the end. */
export const resultFor = (seat: number, outcome: GameHistoryItem["outcome"]): GameHistoryItem["result"] =>
  !outcome ? null : outcome.kind === "draw" ? "draw" : outcome.winner === seat ? "won" : "lost";

export interface DeckRecord { deckId: number; last: number; won: number; lost: number; drawn: number }

/** One record per deck the owner played, the last played first. A game that
 * ended without a result counts as played, but neither won nor lost. */
export function deckRecords(games: readonly Pick<GameHistoryItem, "deckId" | "ended" | "result">[]): DeckRecord[] {
  const records = new Map<number, DeckRecord>();
  for (const game of games) {
    if (game.deckId === undefined) continue;
    const record = records.get(game.deckId) ?? { deckId: game.deckId, last: 0, won: 0, lost: 0, drawn: 0 };
    record.last = Math.max(record.last, game.ended);
    const result = gameResult(game);
    if (result === "Won") record.won++;
    else if (result === "Lost") record.lost++;
    else if (result === "Draw") record.drawn++;
    records.set(game.deckId, record);
  }
  return [...records.values()].sort((a, b) => b.last - a.last);
}

const day = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const dayAndYear = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", year: "numeric" });

/** "Oct 20", with the year once it is not this one. */
export const gameDate = (at: number, now = Date.now()): string =>
  (new Date(at).getFullYear() === new Date(now).getFullYear() ? day : dayAndYear).format(at);

/** "today", "yesterday", "3 days ago", then the date. */
export function playedWhen(at: number, now = Date.now()): string {
  const days = calendarDaysAgo(at, now);
  return days <= 0 ? "today" : days === 1 ? "yesterday" : days < 7 ? `${days} days ago` : gameDate(at, now);
}

/** What a seat played: its commanders, or without any its deck's name; "" when neither is known. */
export const seatDeck = (seat: Pick<GameHistoryItem["seats"][number], "commanders" | "deck_name"> | undefined): string => seat?.commanders.join(" + ") || seat?.deck_name || "";

/** "Atraxa" for "Atraxa, Praetors' Voice": the front face's name before its epithet. */
export const shortCommanders = (names: readonly string[]): string => names.map(name => name.split(/, | \/\/ /)[0]).join(" + ");
