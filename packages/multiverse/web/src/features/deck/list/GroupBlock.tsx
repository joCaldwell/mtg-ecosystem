// One heading and its rows. While a filter is active it draws only its
// matching rows, and nothing when none match.

import { useState, type ReactNode } from "react";
import type { DeckCard, ProposalItem } from "../../../api/client.ts";
import { filterGroup, type DeckFilterMatches } from "../../../domain/deckSearch.ts";
import type { GroupStatus } from "../../../domain/grouping.ts";
import type { CardMark } from "../../../domain/marks.ts";
import type { GroupCost } from "../../../domain/price.ts";
import { CardRow } from "./CardRow.tsx";
import { GroupHeader } from "./GroupHeader.tsx";
import styles from "./GroupBlock.module.css";
import { useDeckList } from "../DeckListStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import { useSharedDeckView } from "../DeckViewContext.ts";
import { useIsPhone } from "../../../app/breakpoints.ts";

// A group this long would leave the other columns empty if it stayed whole,
// as in a deck with no slots where every card is unfiled.
const LONG_GROUP = 30;
// A reader's phone shows a long group's first rows and a way to the rest.
const FOLD_OVER = 6, FOLD_TO = 5;

/** The rows a reader's phone shows of a list, and the button to the rest. */
export function useReaderFold<T>(rows: T[], filtering: boolean): { rows: T[]; more: ReactNode } {
  const { viewer } = useDeckList();
  const phone = useIsPhone();
  const [unfolded, setUnfolded] = useState(false);
  if (!viewer || !phone || filtering || rows.length <= FOLD_OVER) return { rows, more: null };
  // A toggle rather than a button that removes itself, so focus stays put.
  return {
    rows: unfolded ? rows : rows.slice(0, FOLD_TO),
    more: <button type="button" className={styles.unfold} aria-expanded={unfolded} onClick={() => setUnfolded(!unfolded)}>{unfolded ? "Show fewer" : `Show all ${rows.length}`}</button>,
  };
}

export interface GroupBlockProps {
  title: string;
  count?: number;
  primaryCount?: number;
  secondaryCount?: number;
  target?: string | null;
  status?: GroupStatus;
  delta?: number;
  cost?: GroupCost;
  cards: DeckCard[];
  proposedAdds?: ProposalItem[];
  secondaryCards?: DeckCard[];
  commandZoneCards?: DeckCard[];
  /** The active filter, if any; unfiltered when omitted or inactive. */
  filter?: DeckFilterMatches;
  marks: Map<string, CardMark>;
  bold?: boolean;
  /** Shown when the group has nothing in it. */
  empty?: ReactNode;
}

export function GroupBlock({ cards: allCards, proposedAdds, secondaryCards = [], commandZoneCards = [], filter, marks, bold, empty, ...head }: GroupBlockProps) {
  const { state: { slots, deck }, readOnly, viewer } = useDeckList();
  const ui = useDeckUi();
  const { reviewCuts } = useSharedDeckView();
  const showPrimary = ui.groupBy === "slot";
  const selectable = !readOnly && deck.category !== "archived";
  const selectedSet = selectable && ui.selected.length > 0 ? new Set(ui.selected) : null;
  const openId = ui.openCard?.oracleId;
  const touchSelecting = ui.selected.length > 0;
  const slotName = (id: number) => slots.find(s => s.id === id)?.name ?? "";
  const filtered = filter?.active ? filterGroup(allCards, filter) : undefined;
  const additions = filter?.active ? proposedAdds?.filter(item => filter.proposedIds?.has(item.oracle_id)) : proposedAdds;
  const cards = filtered === null ? [] : filtered?.cards ?? allCards;
  // Before the early returns: a hook runs on every render.
  const fold = useReaderFold(cards, !!filter?.active);
  if (filtered === null && !additions?.length) return null;
  // Contributors are drawn in their own primary group when they match.
  const contributors = !filter?.active;
  // A reader sees neither empty groups nor the owner's targets.
  const nothing = cards.length === 0 && !additions?.length && secondaryCards.length === 0 && commandZoneCards.length === 0;
  if (viewer && nothing) return null;
  const rows = fold.rows;
  const long = cards.length + (additions?.length ?? 0) > LONG_GROUP;
  return (
    // A long group may cross columns; DeckList names it again at the top of
    // each column it continues into (data-continues, useContinuedGroups).
    <section className={`${styles.group} ${long ? styles.long : ""}`} data-continues={long ? head.title : undefined}>
      <GroupHeader {...head} {...(viewer ? { target: null, status: "untargeted" as const } : {})} matched={filter?.active ? filtered?.matched ?? 0 : undefined} />
      {rows.map((c) => (
        <CardRow
          key={c.oracle_id}
          card={c}
          purpose={showPrimary && c.role !== "card" && c.slot_id != null ? `Primary: ${slotName(c.slot_id)}` : undefined}
          filterMatch={!!filtered}
          quantity={c.quantity}
          mark={marks.get(c.oracle_id)}
          bold={bold}
          selectable={selectable}
          selected={selectedSet?.has(c.oracle_id) ?? false}
          open={openId === c.oracle_id}
          proposedCut={reviewCuts?.has(c.oracle_id) ?? false}
          touchSelecting={touchSelecting}
        />
      ))}
      {fold.more}
      {additions?.map(item => (
        <CardRow
          key={`add-${item.id}`}
          card={{ ...item, printings: undefined, name: item.card_name }}
          proposedAdd
          filterMatch={filter?.active}
          mark={marks.get(item.oracle_id)}
          open={openId === item.oracle_id}
        />
      ))}
      {contributors && commandZoneCards.length > 0 && (
        <details className={styles.secondary}>
          <summary>Primary contributors in the command zone</summary>
          {commandZoneCards.map(c => (
            <CardRow key={`command-${c.oracle_id}`} card={c} quantity={c.quantity} purpose="Primary purpose, command zone"
              mark={marks.get(c.oracle_id)} selectable={selectable} selected={selectedSet?.has(c.oracle_id) ?? false}
              open={openId === c.oracle_id} proposedCut={reviewCuts?.has(c.oracle_id) ?? false} touchSelecting={touchSelecting} />
          ))}
        </details>
      )}
      {contributors && secondaryCards.length > 0 && (
        <details className={styles.secondary}>
          <summary>{head.primaryCount} primary, {head.secondaryCount} secondary {head.secondaryCount === 1 ? "contributor" : "contributors"}</summary>
          {secondaryCards.map(c => (
            <CardRow key={`secondary-${c.oracle_id}`} card={c} quantity={c.quantity}
              purpose={c.slot_id == null ? "Secondary purpose, no primary slot" : `Secondary purpose, primary: ${slotName(c.slot_id)}`}
              mark={marks.get(c.oracle_id)} selectable={selectable} selected={selectedSet?.has(c.oracle_id) ?? false}
              open={openId === c.oracle_id} proposedCut={reviewCuts?.has(c.oracle_id) ?? false} touchSelecting={touchSelecting} />
          ))}
        </details>
      )}
      {nothing && empty}
    </section>
  );
}
