import type { GameOutcome, MatchSummary } from "./contracts.ts";

const WORDS: Record<number, string> = { 3: "three", 5: "five" };
/** "Best of three, game 2". Never "game 2 of 3": a match can end before its last game, and a draw adds one. */
export const matchGame = (length: number, number: number): string => `Best of ${WORDS[length] ?? length}, game ${number}`;

export interface MatchScore {
  /** Games won, by seat. */
  wins: number[];
  decided: boolean;
}
/** The score once these games are played. */
export function matchScore({ length, games, wins }: Pick<MatchSummary, "length" | "wins"> & { games: readonly { outcome: GameOutcome | null }[] }): MatchScore {
  const won = wins.map((_, seat) => games.filter(({ outcome }) => outcome?.kind === "win" && outcome.winner === seat).length);
  return { wins: won, decided: Math.max(...won) > length / 2 };
}
