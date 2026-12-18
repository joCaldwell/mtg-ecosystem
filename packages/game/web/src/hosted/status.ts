import type { GameRecord } from "../../../shared/contracts.ts";

/** A saved game's state in a few words. */
export function gameStatus(game: GameRecord): string {
  if (game.outcome?.kind === "draw") return "Draw";
  if (game.outcome?.kind === "win") return game.outcome.winner === 0 ? "You won" : `Seat ${game.outcome.winner + 1} won`;
  if (game.pause === "human_timeout") return "Interrupted · decision timed out";
  if (game.pause === "lifetime_exceeded") return "Interrupted · game timed out";
  if (game.pause === "owner_paused") return "Paused by you";
  if (game.pause === "owner_ended") return "Ended by you";
  if (game.pause === "rule_fault") return "Stopped · rules error";
  return {
    active: "In progress", completed: "Complete", interrupted: "Interrupted", paused: "Paused", provisioning: "Preparing game",
  }[game.state];
}
