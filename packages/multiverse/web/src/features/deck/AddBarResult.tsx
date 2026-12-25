import { memo } from "react";
import type { AnnotatedResult } from "../../domain/search.ts";
import { ManaCost, Price } from "../../mtg/index.ts";
import { Mark } from "./list/Mark.tsx";
import styles from "./AddBarResult.module.css";

export interface AddBarResultProps {
  result: AnnotatedResult;
  id: string;
  index: number;
  highlighted: boolean;
  onHighlight: (index: number) => void;
}

/** What to know before opening it, in a word; the preview says the rest. */
function status({ inDeck, onSide, onMaybe, legal, proposed, lastRejection }: AnnotatedResult): string | null {
  if (inDeck) return "in deck";
  if (onSide) return "sideboard";
  if (onMaybe) return "maybe list";
  if (!legal) return "not legal";
  if (proposed) return "proposed";
  return lastRejection ? "rejected" : null;
}

/** One line of the results: picking it shows the card beside the list. */
export const AddBarResult = memo(function AddBarResult({ result, id, index, highlighted, onHighlight }: AddBarResultProps) {
  const { card, inDeck, onSide, onMaybe, unplayable, legal } = result;
  const word = status(result);
  return (
    <div id={id} role="option" aria-selected={highlighted} className={styles.row}
      data-here={inDeck || onSide || onMaybe || undefined} onClick={() => onHighlight(index)}>
      <span className={styles.label}>
        <span className={styles.name}>{card.name}</span>
        {word && <span className={styles.status}>{word}</span>}
        {legal && unplayable && <Mark kind="unplayable" />}
      </span>
      <span className={styles.cost}><ManaCost cost={card.mana_cost} /></span>
      <Price currency={card.currency} cents={card.cents} column />
    </div>
  );
});
