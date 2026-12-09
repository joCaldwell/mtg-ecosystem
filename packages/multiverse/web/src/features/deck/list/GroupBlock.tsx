// One heading and its rows. In review mode the group also draws the cards
// the pending proposals would add, after its own rows. While a filter is
// active it draws only its matching rows, and nothing when none match.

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
  projected?: number;
  cost?: GroupCost;
  cards: DeckCard[];
  secondaryCards?: DeckCard[];
  commandZoneCards?: DeckCard[];
  /** The active filter, if any; unfiltered when omitted or inactive. */
  filter?: DeckFilterMatches;
  /** Pending adds, drawn only while reviewing. */
  adds?: ProposalItem[];
  /** oracle_ids with a pending cut, drawn only while reviewing. */
  cuts?: Set<string>;
  /** oracle_ids belonging to the decision under the review cursor. */
  current: Set<string>;
  marks: Map<string, CardMark>;
  bold?: boolean;
  /** Shown when the group has nothing in it. */
  empty?: ReactNode;
}

export function GroupBlock({ cards: allCards, secondaryCards = [], commandZoneCards = [], filter, adds: allAdds = [], cuts, current, marks, bold, empty, ...head }: GroupBlockProps) {
  const { state: { slots }, viewer } = useDeckList();
  const showPrimary = useDeckUi().groupBy === "slot";
  const slotName = (id: number) => slots.find(s => s.id === id)?.name ?? "";
  const filtered = filter?.active ? filterGroup({ cards: allCards, adds: allAdds }, filter, cuts) : undefined;
  // Before the early returns: a hook runs on every render.
  const fold = useReaderFold(filtered?.cards ?? allCards, !!filtered);
  if (filtered === null) return null;
  const { cards, adds } = filtered ?? { cards: allCards, adds: allAdds };
  // Contributors are drawn in their own primary group when they match.
  const contributors = !filtered;
  // A reader sees neither empty groups nor the owner's targets.
  const nothing = cards.length === 0 && secondaryCards.length === 0 && commandZoneCards.length === 0 && adds.length === 0;
  if (viewer && nothing) return null;
  const rows = fold.rows;
  const long = cards.length + adds.length > LONG_GROUP;
  return (
    // A long group may cross columns; DeckList names it again at the top of
    // each column it continues into (data-continues, useContinuedGroups).
    <section className={`${styles.group} ${long ? styles.long : ""}`} data-continues={long ? head.title : undefined}>
      <GroupHeader {...head} {...(viewer ? { target: null, status: "untargeted" as const } : {})} matched={filtered?.matched} />
      {rows.map((c) => (
        <CardRow
          key={c.oracle_id}
          card={c}
          purpose={showPrimary && c.role !== "card" && c.slot_id != null ? `Primary: ${slotName(c.slot_id)}` : undefined}
          filterMatch={!!filtered}
          quantity={c.quantity}
          change={cuts?.has(c.oracle_id) ? "cut" : undefined}
          mark={marks.get(c.oracle_id)}
          bold={bold}
          current={current.has(c.oracle_id)}
        />
      ))}
      {fold.more}
      {adds.map((item) => (
        <CardRow
          key={`add-${item.id}`}
          card={{ ...item, name: item.card_name }}
          filterMatch={!!filtered}
          change="add"
          mark={marks.get(item.oracle_id)}
          current={current.has(item.oracle_id)}
        />
      ))}
      {contributors && commandZoneCards.length > 0 && (
        <details className={styles.secondary}>
          <summary>Primary contributors in the command zone</summary>
          {commandZoneCards.map(c => (
            <CardRow key={`command-${c.oracle_id}`} card={c} quantity={c.quantity} purpose="Primary purpose, command zone"
              change={cuts?.has(c.oracle_id) ? "cut" : undefined}
              mark={marks.get(c.oracle_id)} current={current.has(c.oracle_id)} />
          ))}
        </details>
      )}
      {contributors && secondaryCards.length > 0 && (
        <details className={styles.secondary}>
          <summary>{head.primaryCount} primary, {head.secondaryCount} secondary {head.secondaryCount === 1 ? "contributor" : "contributors"}</summary>
          {secondaryCards.map(c => (
            <CardRow key={`secondary-${c.oracle_id}`} card={c} quantity={c.quantity}
              purpose={c.slot_id == null ? "Secondary purpose, no primary slot" : `Secondary purpose, primary: ${slotName(c.slot_id)}`}
              change={cuts?.has(c.oracle_id) ? "cut" : undefined}
              mark={marks.get(c.oracle_id)} current={current.has(c.oracle_id)} />
          ))}
        </details>
      )}
      {nothing && empty}
    </section>
  );
}
