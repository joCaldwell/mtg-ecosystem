import { useCallback, useLayoutEffect, useSyncExternalStore } from "react";
import { api, type DeckCard } from "../../../api/client.ts";
import { CopyEdit } from "../../../domain/copies.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";

// Outlives the panel, so a write still under way when it closes is finished,
// and one that opens on the same card meanwhile goes on from it.
const edits = new Map<string, CopyEdit>();

/** The one place the owner changes how many copies of a card a deck holds. */
export function useCopies(card: DeckCard): CopyEdit {
  const { deckId, run } = useDeck();
  const { revision } = useDeckState().deck;
  const id = card.oracle_id, key = `${deckId}:${id}`;
  let edit = edits.get(key);
  if (!edit) edits.set(key, edit = new CopyEdit({ quantity: card.quantity, side: card.side, revision }, card.copy_limit));
  const current = edit;
  useSyncExternalStore(useCallback(listener => {
    edits.set(key, current);
    const leave = current.subscribe(listener);
    return () => {
      leave();
      // Leaving with a run unsaved (another card, a closed panel) still saves it.
      void current.flush().then(() => { if (current.idle && edits.get(key) === current) edits.delete(key); });
    };
  }, [key, current]), () => `${current.shown("quantity")}/${current.shown("side")}/${current.limit}`);
  useLayoutEffect(() => { current.sync({ quantity: card.quantity, side: card.side, revision }, card.copy_limit); }, [current, card.quantity, card.side, revision, card.copy_limit]);
  useLayoutEffect(() => {
    current.save = async change => {
      // No Try again: sent later, these counts could undo a newer change.
      const done = await run(() => api.updateCard(deckId, id, change), words => `That change didn't save. ${words}`);
      if (!done?.state) return null;
      const { quantity = 0, side = 0 } = done.state.cards.find(c => c.oracle_id === id) ?? {};
      return { quantity, side, revision: done.state.deck.revision };
    };
  }, [current, run, deckId, id]);
  return current;
}
