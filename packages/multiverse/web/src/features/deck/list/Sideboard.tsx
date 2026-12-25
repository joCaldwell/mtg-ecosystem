import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import type { DeckCard } from "../../../api/client.ts";
import type { DeckFilterMatches } from "../../../domain/deckSearch.ts";
import type { CardMark } from "../../../domain/marks.ts";
import { Text } from "../../../ui/index.ts";
import { useDeckList } from "../DeckListStore.tsx";
import { useReaderFold } from "./GroupBlock.tsx";
import { MaybeRow } from "./MaybeRow.tsx";
import styles from "./MaybeList.module.css";

/** The sideboard, under the deck and counted apart from it. A card with copies
 *  in both piles has a row in each. Hidden while empty. */
export function Sideboard({ cards, marks, filter }: { cards: DeckCard[]; marks: Map<string, CardMark>; filter?: DeckFilterMatches }) {
  const { state } = useDeckList();
  const shown = filter ? cards.filter((card) => filter.cardIds.has(card.oracle_id)) : cards;
  const fold = useReaderFold(shown, !!filter);
  if (!shown.length) return null;
  const count = state.computed.side_count, max = formatOf(state.deck.format).sideboard;
  return (
    <section className={styles.maybe} aria-label="Sideboard">
      <div className={styles.head}>
        <h2 className={styles.title}>Sideboard</h2>
        <Text tone={count > max ? "warn" : "soft"} size="sm">
          {filter ? `${shown.reduce((n, card) => n + card.side, 0)} of ${count}` : `${count} / ${max}`}
        </Text>
      </div>
      <div data-card-list className={styles.rows}>{fold.rows.map((card) => (
        <MaybeRow key={card.oracle_id} card={card} quantity={card.side} mark={marks.get(card.oracle_id)} filterMatch={!!filter} />
      ))}</div>
      {fold.more}
    </section>
  );
}
