import type { SeatPlayer, StoredGame } from "../shared/contracts.ts";

/** Who plays the seat, as its host last told the site. */
export const playerOf = (game: Pick<StoredGame, "handed">, seat: number): SeatPlayer => {
  const { player, changes } = game.handed?.find(handed => handed.seat === seat) ?? { player: "person", changes: 0 };
  return { player, changes };
};
/** Keeps what the host told of a seat, unless something newer is known: a status may be older than an answer. */
export function heard(game: StoredGame, seat: number, { player, changes }: SeatPlayer): void {
  if (changes <= playerOf(game, seat).changes) return;
  game.handed = [...(game.handed ?? []).filter(handed => handed.seat !== seat), { seat, player, changes }].sort((a, b) => a.seat - b.seat);
}
/** The people who play their own seat. `gone` is whoever left for good. */
export const playing = (game: StoredGame, gone: readonly number[]): number[] =>
  game.modes.flatMap((mode, seat) => mode === "person" && !gone.includes(seat) && !game.out?.includes(seat) && playerOf(game, seat).player === "person" ? [seat] : []);
