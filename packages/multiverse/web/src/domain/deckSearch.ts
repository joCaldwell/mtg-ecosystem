import { nameIncludes } from "@mtg-ecosystem/deck-builder/card-names";
import type { DeckCard } from "../api/client.ts";
import { quantityOf } from "./cards.ts";
import type { DeckLayout } from "./grouping.ts";

export type TagMatch = "any" | "all";

export interface TagFilter {
  ids: number[];
  match: TagMatch;
  inverted?: boolean;
}

export function matchesTags(tagIds: number[], filter: TagFilter): boolean {
  if (filter.ids.length === 0) return true;
  const has = (id: number) => tagIds.includes(id);
  const matches = filter.match === "all" ? filter.ids.every(has) : filter.ids.some(has);
  return filter.inverted ? !matches : matches;
}

export interface DeckFilterMatches {
  active: boolean;
  cardIds: Set<string>;
  proposedIds?: Set<string>;
}

/** Identify matches. The layout itself is never changed: totals, targets and
 *  checks keep describing the whole deck; the list hides what does not match. */
export function matchDeckList(
  layout: DeckLayout,
  searchTerm: string,
  tags: TagFilter = { ids: [], match: "any" },
  /** A further filter by oracle_id (domain/liveFilter.ts). */
  keep?: (oracleId: string) => boolean,
): DeckFilterMatches {
  const query = searchTerm.trim();
  const result: DeckFilterMatches = {
    active: !!query || tags.ids.length > 0 || !!keep,
    cardIds: new Set(),
  };
  if (!result.active) return result;

  const liveMatch = (id: string) => !keep || keep(id);
  const matches = (card: DeckCard) => (!query || nameIncludes(card.name, query)) && matchesTags(card.tag_ids, tags) && liveMatch(card.oracle_id);
  const visitCards = (list: DeckCard[]) => {
    for (const card of list) if (matches(card)) result.cardIds.add(card.oracle_id);
  };
  visitCards(layout.commanders);
  for (const group of layout.groups) visitCards(group.cards);
  visitCards(layout.companions);
  visitCards(layout.side);
  visitCards(layout.maybe);
  const additions = layout.groups.flatMap(group => group.proposedAdds ?? []);
  if (additions.length) {
    const tagsByCard = new Map([...layout.commanders, ...layout.groups.flatMap(group => group.cards),
      ...layout.companions, ...layout.side, ...layout.maybe].map(card => [card.oracle_id, card.tag_ids]));
    result.proposedIds = new Set(additions.filter(item =>
      (!query || nameIncludes(item.card_name, query)) && matchesTags(tagsByCard.get(item.oracle_id) ?? [], tags) && liveMatch(item.oracle_id),
    ).map(item => item.oracle_id));
  }
  return result;
}

/** How many rows a filter leaves in the list: each matching card once. */
export function matchCount(matches: DeckFilterMatches): number {
  return matches.proposedIds ? new Set([...matches.cardIds, ...matches.proposedIds]).size : matches.cardIds.size;
}

/** What one group draws while a filter is active: only its matching rows, and
 *  `matched`, the copies among them, for the header's "2 of 14".
 *  Secondary and command-zone contributors are left out; each of those cards
 *  is drawn in its own primary group (or the commander's) when it matches.
 *  `null` means the group has nothing to show and is hidden. */
export function filterGroup(rows: DeckCard[], matches: DeckFilterMatches): { cards: DeckCard[]; matched: number } | null {
  const cards = rows.filter((card) => matches.cardIds.has(card.oracle_id));
  return cards.length ? { cards, matched: quantityOf(cards) } : null;
}

/** The list's one line when a filter leaves nothing. */
export function noMatchesLine(searchTerm: string, filtersActive: boolean): string {
  const query = searchTerm.trim();
  if (!query) return "No cards in this deck match these filters.";
  return `No cards in this deck match “${query}”${filtersActive ? " with these filters" : ""}.`;
}
