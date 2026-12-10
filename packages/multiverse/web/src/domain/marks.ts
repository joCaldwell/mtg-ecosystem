import type { DeckListState, Memory } from "../api/client.ts";

export interface CardMark {
  memories: number;
}

/**
 * Which cards carry an active memory worth a marker in the list (global ones,
 * and this deck's). Keyed by oracle_id; only marked cards appear. Decisions
 * live in History, not on the row.
 */
export function cardMarks(state: DeckListState, memories: Memory[]): Map<string, CardMark> {
  const marks = new Map<string, CardMark>();
  for (const m of memories) {
    if (m.status !== "active") continue;
    if (m.scope === "deck" && m.deck_id !== state.deck.id) continue;
    for (const c of new Set(m.cards.map((x) => x.oracle_id))) marks.set(c, { memories: (marks.get(c)?.memories ?? 0) + 1 });
  }
  return marks;
}
