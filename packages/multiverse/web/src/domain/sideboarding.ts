import { sizeFits, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { PoolCard } from "../api/client.ts";
import { byCurve } from "./cards.ts";

export type Pile = "deck" | "sideboard";
export interface PileCard { card: PoolCard; count: number; /** Against the last game. */ change: number }
export interface PileView { cards: PileCard[]; count: number; /** The size it is counted against. */ of: number; /** What makes its size wrong, or null. */ problem: string | null }
/** Copies moved into the deck since the last game, by card; fewer than none moved out. */
export type Moves = Readonly<Record<string, number>>;

/** Both piles as they stand after `moves`, lands last. A card that moved
 * keeps its place in both, at none if need be, so no other slides under the
 * pointer and the keyboard stays on it. */
export function pilesOf(pool: readonly PoolCard[], moves: Moves, format: Format): Record<Pile, PileView> {
  const land = (card: PoolCard) => Number(/\bLand\b/.test(card.type_line));
  const sorted = [...pool].sort((a, b) => land(a) - land(b) || byCurve(a, b));
  const pile = (which: Pile, sign: 1 | -1) => {
    const cards = sorted.map(card => {
      const change = sign * (moves[card.oracle_id] ?? 0) || 0;
      return { card, count: card[which] + change, change };
    }).filter(({ card, count }) => count > 0 || card[which] > 0 || card.oracle_id in moves);
    return { cards, count: cards.reduce((n, { count }) => n + count, 0) };
  };
  const deck = pile("deck", 1), sideboard = pile("sideboard", -1);
  const { min, max = Infinity } = format.deck, beyond = sideboard.count - format.sideboard;
  return {
    deck: { ...deck, of: min, problem: sizeFits(format, deck.count) ? null : deck.count < min ? `add ${min - deck.count}` : `remove ${deck.count - max}` },
    sideboard: { ...sideboard, of: format.sideboard, problem: beyond > 0 ? `remove ${beyond}` : null },
  };
}

/** One copy to the other pile. */
export const move = (moves: Moves, id: string, to: Pile): Moves => ({ ...moves, [id]: (moves[id] ?? 0) + (to === "deck" ? 1 : -1) });
