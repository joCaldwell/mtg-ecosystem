// Actions for the card in the details pane, including a touch-accessible way
// to start a bulk selection.

import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { api, type DeckCard, type Envelope } from "../../../api/client.ts";
import type { Copies } from "../../../domain/copies.ts";
import { Button, Icon } from "../../../ui/index.ts";
import { useDeck, useDeckState } from "../DeckStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import { useCopies } from "./useCopies.ts";
import styles from "./CardActions.module.css";

export function CardActions({ oracleId, owned }: { oracleId: string; owned: DeckCard | undefined }) {
  const { deckId, run } = useDeck();
  const { deck } = useDeckState();
  const format = formatOf(deck.format);
  const remove = () => run(() => api.removeCard(deckId, oracleId, { quantity: 0, side: 0, maybe: true }));

  if (!owned)
    return (
      <div className={styles.actions}>
        <Button tone="add" icon={<Icon name="plus" />} onClick={() => void run(() => api.addCard(deckId, oracleId))}>
          Add to deck
        </Button>
        {format.sideboard > 0 && <Button onClick={() => void run(() => api.addCard(deckId, oracleId, { side: 1 }))}>Add to sideboard</Button>}
        <Button onClick={() => void run(() => api.addCard(deckId, oracleId, { maybe: true }))}>Add to maybe list</Button>
      </div>
    );

  if (owned.maybe)
    return (
      <div className={styles.actions}>
        <Button tone="add" icon={<Icon name="plus" />} onClick={() => void run(() => api.updateCard(deckId, oracleId, { maybe: false, expected: { quantity: 0, side: 0, maybe: true } }))}>
          Add to the deck
        </Button>
        {format.sideboard > 0 && <Button onClick={() => void run(() => api.addCard(deckId, oracleId, { side: 1 }))}>Add to sideboard</Button>}
        <Button tone="cut" icon={<Icon name="trash" />} onClick={() => void remove()}>
          Remove from maybe list
        </Button>
      </div>
    );

  return <OwnedActions owned={owned} />;
}

function OwnedActions({ owned }: { owned: DeckCard }) {
  const { deckId, run } = useDeck();
  const { deck } = useDeckState();
  const ui = useDeckUi();
  const format = formatOf(deck.format), oracleId = owned.oracle_id;
  const copies = useCopies(owned), quantity = copies.shown("quantity"), side = copies.shown("side");
  // Counts still being saved land first, or they would follow a card that has left.
  const after = async (change: (expected: Copies) => Promise<Envelope>) => { await copies.flush(); await run(() => change(copies.saved)); };
  return (
    <div className={styles.actions}>
      {/* Bulk selection is of the deck's own rows. */}
      {quantity > 0 && <Button aria-pressed={ui.selected.includes(oracleId)} onClick={() => ui.toggleSelected(oracleId)}>Select card</Button>}
      {/* A deck of a format without commanders goes by one card's art. */}
      {deckId > 0 && !format.commanders && quantity > 0 && deck.cover_oracle_id !== oracleId &&
        <Button onClick={() => void run(() => api.setDeckCover(deckId, oracleId))}>Use as cover</Button>}
      {/* A commander or companion is changed through its role first. */}
      {owned.role === "card" && <>
        {format.sideboard > 0 && quantity > 0 && <Button onClick={() => copies.move(-1)}>{quantity > 1 ? "Move one to sideboard" : "Move to sideboard"}</Button>}
        {side > 0 && <Button onClick={() => copies.move(1)}>{side > 1 ? "Move one to deck" : "Move to deck"}</Button>}
        {/* The maybe list holds a card, not copies, so only a card in one pile can go there. */}
        {!(quantity && side) && <Button onClick={() => void after(expected => api.updateCard(deckId, oracleId, { maybe: true, expected }))}>Move to maybe</Button>}
        <Button tone="cut" icon={<Icon name="trash" />} onClick={() => void after(expected => api.removeCard(deckId, oracleId, expected))}>
          {quantity + side > 1 ? "Cut all copies" : "Cut"}
        </Button>
      </>}
    </div>
  );
}
