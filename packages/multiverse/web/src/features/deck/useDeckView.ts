// The deck as it is drawn: grouped, with the per-card markers. Everything here is derived from the server composite by the pure
// functions in domain/, memoised so the list does not regroup on every
// keystroke elsewhere on the page.

import { useMemo } from "react";
import type { Memory, ProposalItem } from "../../api/client.ts";
import { matchDeckList, type DeckFilterMatches } from "../../domain/deckSearch.ts";
import { layoutDeck, type DeckLayout } from "../../domain/grouping.ts";
import { cardMarks, type CardMark } from "../../domain/marks.ts";
import { useDeckList } from "./DeckListStore.tsx";
import { useDeckUi } from "./DeckUi.tsx";

export interface DeckViewModel {
  layout: DeckLayout;
  marks: Map<string, CardMark>;
  matches: DeckFilterMatches;
  reviewCuts?: ReadonlySet<string>;
}

/** `memories: false` for read-only views: a shared deck's viewer has no
 *  memories to mark, and the phone view does not show them. */
export function useDeckView(memories: Memory[] = [], additions?: readonly ProposalItem[]): DeckViewModel {
  const { state } = useDeckList();
  const { groupBy, sortBy, searchTerm, tagIds, tagMatch, tagInverted } = useDeckUi();
  // Active memories of every scope; cardMarks keeps the global ones and this deck's.

  const layout = useMemo(() => layoutDeck(state, groupBy, sortBy, additions), [state, groupBy, sortBy, additions]);
  const marks = useMemo(() => cardMarks(state, memories), [state, memories]);
  const matches = useMemo(() => matchDeckList(
    layout,
    searchTerm,
    { ids: tagIds.filter((id) => state.tags.some((tag) => tag.id === id)), match: tagMatch, inverted: tagInverted },
  ), [layout, searchTerm, tagIds, tagMatch, tagInverted, state.tags]);

  return { layout, marks, matches };
}
