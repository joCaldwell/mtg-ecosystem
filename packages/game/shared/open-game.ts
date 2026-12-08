import type { GameRecord } from "./contracts.ts";

/** The owner's game that keeps another from starting: one not yet ended, or
 * an ended one whose automated seats have not all stopped. The coordinator
 * refuses a launch while one exists; the Play page shows it in place of Start. */
export function openGame<T extends Pick<GameRecord, "state" | "consumers_stopped">>(games: readonly T[]): T | undefined {
  return games.find(game => !["completed", "interrupted"].includes(game.state) || !game.consumers_stopped);
}
