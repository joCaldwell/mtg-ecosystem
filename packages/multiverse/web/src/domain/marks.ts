import type { DeckListState, Memory } from "../api/client.ts";
import { pendingOf } from "./grouping.ts";

export interface CardMark {
  memories: number;
  /** Not on the list of cards live games play now. */
  unplayable?: boolean;
  /** Its format does not have this card, or bans it. */
  illegal?: boolean;
}

/**
 * Which cards carry an active memory worth a marker in the list (global ones,
 * and this deck's), can't be played live or isn't legal. Keyed by oracle_id; only marked cards appear. Decisions
 * live in History, not on the row.
 */
export function cardMarks(state: DeckListState, memories: Memory[], playable: ReadonlySet<string> | null = null): Map<string, CardMark> {
  const marks = new Map<string, CardMark>();
  // List cards and proposed adds alike: the filter keeps both.
  if (playable) for (const { oracle_id } of [...state.cards, ...pendingOf(state)])
    if (!playable.has(oracle_id)) marks.set(oracle_id, { memories: 0, unplayable: true });
  for (const p of state.computed.problems) if (p.code === "not_legal" || p.code === "banned")
    marks.set(p.oracle_id, { memories: 0, ...marks.get(p.oracle_id), illegal: true });
  for (const m of memories) {
    if (m.status !== "active") continue;
    if (m.scope === "deck" && m.deck_id !== state.deck.id) continue;
    for (const c of new Set(m.cards.map((x) => x.oracle_id))) marks.set(c, { ...marks.get(c), memories: (marks.get(c)?.memories ?? 0) + 1 });
  }
  return marks;
}
