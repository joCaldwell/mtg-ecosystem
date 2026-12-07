// A saved engine (contract §6): a named combo or plan, with its pieces checked
// against the list as it is now.

import type { Ref } from "react";
import type { Engine } from "../../../api/client.ts";
import { RichText, useCardHover } from "../../../mtg/index.ts";
import { Box, Button, Chip, Icon, IconButton } from "../../../ui/index.ts";
import { useDeckList } from "../DeckListStore.tsx";
import { useDeckUi } from "../DeckUi.tsx";
import styles from "./EngineCard.module.css";

/** Without onEdit and onRemove it is read-only: a shared deck or the phone view. */
export function EngineCard({ engine, editRef, onEdit, onRemove }: { engine: Pick<Engine, "name" | "description" | "pieces">; editRef?: Ref<HTMLButtonElement>; onEdit?: () => void; onRemove?: () => void }) {
  const { state } = useDeckList();
  const ui = useDeckUi();
  const hover = useCardHover();
  const missing = engine.pieces.filter((p) => !p.in_deck).length;

  return (
    <Box>
      <div className={styles.head}>
        <h3 className={styles.name}>{engine.name}</h3>
        {missing > 0 ? <Chip tone="warn">{missing} missing</Chip> : <Chip tone="add">complete</Chip>}
        {onEdit && onRemove && <span className={styles.actions}>
          <Button ref={editRef} size="sm" reach disabled={state.deck.category === "archived"} onClick={onEdit} aria-label={`Edit the engine ${engine.name}`}>
            Edit
          </Button>
          <IconButton tone="danger" disabled={state.deck.category === "archived"} onClick={onRemove} label={`Remove ${engine.name}`} size="sm">
            <Icon name="trash" />
          </IconButton>
        </span>}
      </div>
      {engine.description.trim() && <RichText text={engine.description} className={styles.description} />}
      {engine.pieces.length > 0 && (
        <div className={styles.pieces}>
          {engine.pieces.map((p) => {
            const parked = !p.in_deck && state.cards.some((c) => c.oracle_id === p.oracle_id && c.maybe);
            return (
              <Chip
                key={p.oracle_id}
                tone={p.in_deck ? "neutral" : "warn"}
                onClick={() => ui.openCardPanel({ oracleId: p.oracle_id, name: p.name })}
                {...hover(p.name)}
              >
                {p.in_deck ? "✓" : "✗"} {p.name}
                {parked && " · on maybe list"}
              </Chip>
            );
          })}
        </div>
      )}
    </Box>
  );
}
