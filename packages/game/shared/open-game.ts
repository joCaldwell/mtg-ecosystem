import type { GameLaunchResult, GameRecord, GameView } from "./contracts.ts";

/** The owner's game that keeps another from starting: one not yet ended, or
 * an ended one whose automated seats have not all stopped. A game with a rules
 * outcome never blocks: its host stops it after the final reads (the native
 * host runs two matches). The coordinator refuses a launch while one exists;
 * the Play page shows it in place of Start. */
export function openGame<T extends Pick<GameRecord, "state" | "consumers_stopped" | "completed_at">>(games: readonly T[]): T | undefined {
  return games.find(game => !["completed", "interrupted"].includes(game.state) || !game.consumers_stopped && game.completed_at === undefined);
}

/** The game a start or resume leads to: one that runs, or that opens by itself once its server has room. */
export function opened({ admission, game }: Pick<GameLaunchResult<{ state: string; launch_ready?: boolean }>, "admission" | "game">): GameView | undefined {
  return admission.state === "supported" && admission.launch_ready && game && (game.state === "active" || game.starting) ? game : undefined;
}

/** The most characters a report's note holds. */
export const REPORT_NOTE_MAX = 2_000;
