import type { GameView } from "../../../shared/contracts.ts";

/** The words for a game standing still at a limit, while its record stays active. */
const AT_LIMIT = { paused: "Paused", stopped: "Stopped" };
/** Display names by seat: people by handle, bots as Bot 1..N (matching the lobby).
 * Playtest-started (`from_board`) games have no lobby bots and keep Seat N. */
export function seatNames(game: { readonly seats: readonly { readonly seat: number; readonly handle: string | null }[]; readonly from_board?: boolean }): (string | null)[] {
  if (game.from_board) return [];
  let bot = 0;
  return game.seats.map(({ seat, handle }) => handle ?? (seat ? `Bot ${++bot}` : null));
}
/** The name of the player in a seat. */
const nameOf = (game: GameView, seat: number) => seatNames(game)[seat] ?? `Seat ${seat + 1}`;
const who = (game: GameView, seat: number, you: string, they: string) => seat === game.viewer ? `You ${you}` : `${nameOf(game, seat)} ${they}`;
/** A shared game runs on seat 0's server. */
const byHost = (game: GameView) => game.owner ? "you" : nameOf(game, 0);
/** A saved game's state in a few words. */
export function gameStatus(game: GameView): string {
  if (game.outcome?.kind === "draw") return "Draw";
  if (game.outcome?.kind === "win") return who(game, game.outcome.winner, "won", "won");
  if (game.pause === "human_timeout") return "Interrupted · decision timed out";
  if (game.pause === "lifetime_exceeded") return "Interrupted · game timed out";
  if (game.pause === "owner_paused") return `Paused by ${byHost(game)}`;
  if (game.pause === "owner_ended") return `Ended by ${byHost(game)}`;
  if (game.pause === "rule_fault") return "Stopped · rules error";
  if (game.state === "active" && game.limit_stop) return AT_LIMIT[game.limit_stop];
  return {
    active: "In progress", completed: "Complete", interrupted: "Interrupted", paused: "Paused", provisioning: "Preparing game",
  }[game.state];
}
/** Why a game is not running, in a sentence. */
export function savedStatus(game: GameView): string {
  if (game.state === "completed") return game.outcome?.kind === "draw" ? "The game ended in a draw."
    : game.outcome?.kind === "win" ? `${who(game, game.outcome.winner, "won", "won")}.` : "The game is complete.";
  if (game.state === "provisioning") return "";
  if (game.pause === "human_timeout") return game.shared && game.pause_seat !== undefined
    ? `${who(game, game.pause_seat, "didn’t answer", "didn’t answer")} for 30 minutes.` : "The game stopped after the human decision time limit.";
  if (game.pause === "person_gone") return `${game.pause_seat === undefined ? "Someone left" : who(game, game.pause_seat, "left", "left")} this game. It ended without a result.`;
  if (game.pause === "lifetime_exceeded") return "The game stopped after the game time limit.";
  if (game.pause === "owner_ended") return game.owner ? "You ended this game." : `${nameOf(game, 0)} ended this game without a result.`;
  if (game.pause === "owner_paused") return game.owner ? "You paused games on this server." : `${nameOf(game, 0)} paused games on their server.`;
  if (game.pause === "consumer_failed") return "An automated opponent stopped running.";
  if (game.pause === "rule_fault") return "The game hit a rules error and can’t continue.";
  if (game.pause === "identity_mismatch") return "The server’s game data didn’t match the saved table.";
  if (game.pause === "native_unavailable") {
    if (game.state === "interrupted") return "The server hosting this game is no longer available.";
    if (game.absent_since == null) return "The server couldn’t keep this game running.";
    return game.owner ? "Lost contact with the game server. Waiting for it to reconnect." : `${nameOf(game, 0)}’s computer is offline. The game waits.`;
  }
  return "";
}
/** What a replay without a result says at its last step. */
export const replayEnd = (game: GameView): string | undefined =>
  game.seats[game.viewer]?.gone ? "You left this game." : game.state === "interrupted" ? savedStatus(game) || undefined : undefined;
/** The table bar's word for a game that is not live. */
export function stoppedLabel(game: GameView): string {
  if (game.state === "completed") return game.outcome?.kind === "draw" ? "Draw"
    : game.outcome?.kind === "win" ? who(game, game.outcome.winner, "win", "wins") : "Game over";
  return game.state === "provisioning" ? "Starting" : game.pause === "rule_fault" ? "Stopped" : game.state === "paused" ? "Paused" : "Ended";
}
