import type { ReactNode } from "react";
import type { DeckState } from "../../api/client.ts";
import { DECK_CATEGORY_LABELS } from "../../domain/deckCategory.ts";
import { Chip } from "../../ui/index.ts";
import styles from "./DeckScrollHeading.module.css";

export function DeckScrollHeading({ deck, shown, review }: { deck: Pick<DeckState["deck"], "name" | "category">; shown: boolean; review: ReactNode }) {
  return <div className={styles.heading} role="region" aria-label="Current deck" hidden={!shown}>
    <span className={styles.name}>{deck.name}</span>
    <Chip className={styles.category}>{DECK_CATEGORY_LABELS[deck.category]}</Chip>
    {review}
  </div>;
}
