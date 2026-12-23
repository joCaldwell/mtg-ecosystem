import type { GameRecord } from "./contracts.ts";

/** A report keeps the whole game, every hand included, so only a game whose
 * other seats have no person behind them can be reported. */
export const reportable = (game: Pick<GameRecord, "opponents">): boolean =>
  (game.opponents ?? []).every(mode => mode === "bot" || mode === "passive");
/** The most characters a report's note holds. */
export const REPORT_NOTE_MAX = 2_000;
