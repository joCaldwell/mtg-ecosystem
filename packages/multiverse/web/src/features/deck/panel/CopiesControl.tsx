import { useEffect, useId, useState } from "react";
import type { DeckCard } from "../../../api/client.ts";
import type { CopyPile } from "../../../domain/copies.ts";
import { ErrorLine, Stepper } from "../../../ui/index.ts";
import { useCopies } from "./useCopies.ts";
import styles from "./CopiesControl.module.css";

/** The copies of a card in one pile: the deck, or the sideboard. A pile can go
 *  to none while the other has copies, and both count toward the card's limit. Mount per card (`key`). */
export function CopiesControl({ card, pile = "quantity" }: { card: DeckCard; pile?: CopyPile }) {
  const what = `${pile === "side" ? "sideboard copy" : "copy"} of ${card.name}`;
  const copies = useCopies(card);
  const count = copies.shown(pile), { min, max } = copies.range(pile);
  // Text being typed; it becomes a count only when it is one the pile can have.
  const [typed, setTyped] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const errorId = useId();
  const refused = error !== null;
  function reset() { setTyped(null); setError(null); }
  // Once the count moves some other way, a refused number is no longer asked for.
  useEffect(() => { if (refused) reset(); }, [count]);

  /** The count a text stands for, or null. */
  const read = (text: string) => /^\d+$/.test(text.trim()) && Number.isSafeInteger(Number(text)) ? Number(text) : null;
  function commit() {
    if (typed === null) return;
    const n = read(typed);
    if (n !== null && copies.set(pile, n)) return reset();
    const together = copies.shown(pile === "side" ? "quantity" : "side") > 0;
    setError(n === null || n < min ? `Enter a whole number of at least ${min}.`
      : `This card allows at most ${card.copy_limit} ${card.copy_limit === 1 ? "copy" : "copies"}${together ? ", deck and sideboard together" : ""}.`);
  }
  function step(delta: 1 | -1) {
    copies.set(pile, copies.shown(pile) + delta);
    reset();
  }

  return <div className={styles.field}>
    <Stepper
      className={styles.control}
      value={typed ?? String(count)}
      invalid={refused}
      aria-describedby={refused ? errorId : undefined}
      aria-label={`${pile === "side" ? "Sideboard copies" : "Copies"} of ${card.name}`}
      upLabel={`Add a ${what}`}
      downLabel={`Remove a ${what}`}
      upDisabled={count >= max}
      downDisabled={count <= min}
      onStepUp={() => step(1)}
      onStepDown={() => step(-1)}
      onChange={(e) => { setTyped(e.target.value); setError(null); }}
      onFocus={(e) => e.currentTarget.select()}
      onBlur={(e) => {
        commit();
        // Moving onto an arrow continues the same edit, so it is one write.
        if (!e.currentTarget.parentElement?.contains(e.relatedTarget)) void copies.flush();
      }}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
        if (e.key === "Enter") { e.preventDefault(); commit(); void copies.flush(); }
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          copies.cancel();
          reset();
        }
      }}
    />
    {error && <ErrorLine id={errorId}>{error}</ErrorLine>}
  </div>;
}
