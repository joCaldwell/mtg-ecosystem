import type { GameRecord } from "./contracts.ts";

/** The owner's game that keeps another from starting: one not yet ended, or
 * an ended one whose automated seats have not all stopped. A game with a rules
 * outcome never blocks: its host stops it after the final reads (the native
 * host runs two matches). The coordinator refuses a launch while one exists;
 * the Play page shows it in place of Start. */
export function openGame<T extends Pick<GameRecord, "state" | "consumers_stopped" | "completed_at">>(games: readonly T[]): T | undefined {
  return games.find(game => !["completed", "interrupted"].includes(game.state) || !game.consumers_stopped && game.completed_at === undefined);
}
