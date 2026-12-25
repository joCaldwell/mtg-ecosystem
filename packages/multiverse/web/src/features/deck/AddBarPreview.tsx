import { formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { useId } from "react";
import type { Slot } from "../../api/client.ts";
import { ptString } from "../../domain/cards.ts";
import type { AnnotatedResult } from "../../domain/search.ts";
import { CardImage, OracleText } from "../../mtg/index.ts";
import { Button, Chip, Text } from "../../ui/index.ts";
import { useDeckState } from "./DeckStore.tsx";
import styles from "./AddBarPreview.module.css";

/** Where an added card goes when not simply into the deck. */
export interface AddTo { maybe?: boolean; side?: number; role?: "commander" }

export interface AddBarPreviewProps {
  result: AnnotatedResult;
  /** Where the card is filed when added; null leaves it unfiled. */
  slot: Slot | null;
  onSlot: (id: number | null) => void;
  /** With no commander yet, a card that can lead the deck offers that first. */
  leads: boolean;
  pending: boolean;
  onView: () => void;
  onAdd: (how?: AddTo) => void;
}

/** The highlighted result in full, and where to put it. */
export function AddBarPreview({ result, slot, onSlot, leads, pending, onView, onAdd }: AddBarPreviewProps) {
  const { slots, computed, deck } = useDeckState();
  const group = useId();
  const { card, inDeck, onSide, onMaybe, legal, unplayable, proposed, memories, lastRejection } = result;
  const said = lastRejection?.reason.trim();
  const choice = (id: number | null, name: string, count?: number) => (
    <label key={id ?? "unfiled"} className={styles.slot}>
      <input type="radio" name={group} checked={(slot?.id ?? null) === id} onChange={() => onSlot(id)} />
      <span>{name}</span>{count !== undefined && <span className={styles.count}>{count}</span>}
    </label>
  );
  return (
    <div className={styles.preview}>
      <div className={styles.card} role="region" aria-label={card.name} tabIndex={0}>
        <div className={styles.picture}><CardImage name={card.name} card={card} /></div>
        <div className={styles.facts}>
          <Text as="p" className={styles.name}>{card.name}</Text>
          <Text as="p" tone="soft">{[card.type_line, ptString(card)].filter(Boolean).join(", ")}</Text>
          <div className={styles.flags}>
            {!legal && <Chip tone="cut">not legal in {formatOf(deck.format).name}</Chip>}
            {legal && unplayable && <Chip tone="warn">not playable in live games yet</Chip>}
            {inDeck && <Chip>in deck</Chip>}
            {onSide && <Chip>sideboard</Chip>}
            {onMaybe && <Chip>maybe list</Chip>}
            {proposed && <Chip tone="agent">proposed</Chip>}
            {memories > 0 && <Chip tone="agent">memory</Chip>}
            {lastRejection && <Chip tone="cut">Previously rejected</Chip>}
          </div>
          {/* The owner's own words are why it is not here. */}
          {said && <p className={styles.said}>You said: “{said}”</p>}
          {card.oracle_text && <OracleText text={card.oracle_text} bare />}
        </div>
      </div>
      <div className={styles.actions} role="group" aria-label={`Actions for ${card.name}`} aria-busy={pending}>
        {inDeck || onSide || onMaybe ? <Button onClick={onView}>View card</Button> : <>
          {slots.length > 0 && <fieldset className={styles.slots}>
            <legend>Add to</legend>
            {slots.map((s) => choice(s.id, s.name, computed.slot_deltas.find((d) => d.slot_id === s.id)?.count ?? 0))}
            {choice(null, "Unfiled")}
          </fieldset>}
          <div className={styles.buttons}>
            {leads && <Button variant="primary" aria-disabled={pending} onClick={() => onAdd({ role: "commander" })}>Add as commander</Button>}
            <Button variant={leads ? "default" : "primary"} aria-disabled={pending} onClick={() => onAdd()}>
              <span className={styles.target}>Add to {slot?.name ?? "deck"}</span>
            </Button>
            {formatOf(deck.format).sideboard > 0 && <Button aria-disabled={pending} onClick={() => onAdd({ side: 1 })}>Add to sideboard</Button>}
            <Button aria-disabled={pending} onClick={() => onAdd({ maybe: true })}>Add to maybe</Button>
          </div>
        </>}
      </div>
    </div>
  );
}
