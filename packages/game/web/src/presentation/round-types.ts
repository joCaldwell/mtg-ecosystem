/** Owner-only observations. A missing count means the seat missed part of play. */
export interface RoundSeat {
  seat: number;
  life: number;
  out: boolean;
  reason?: string;
  totals?: { damage: number; drawn: number; spells: number; gained: number };
}
export interface GameRound { final?: true; round: number; cursor: string; seats: RoundSeat[] }
