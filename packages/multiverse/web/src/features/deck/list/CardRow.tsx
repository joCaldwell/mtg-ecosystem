import { copyPrices } from "../../../domain/price.ts";
import type { DeckCard } from "../../../api/client.ts";
import { PrintingMark } from "../printing/Choices.tsx";
// Primary activation inspects a card. Right-click, modifier-click and
// Shift+Space toggle bulk selection.

import { memo, type KeyboardEvent, type MouseEvent } from "react";
import type { CardMark } from "../../../domain/marks.ts";
import { ManaCost, Price, useCardHover, useCardInspect, type CardInfo } from "../../../mtg/index.ts";
import { useDeckUiActions } from "../DeckUi.tsx";
import { Mark } from "./Mark.tsx";
import styles from "./CardRow.module.css";

export interface CardRowProps {
  card: CardInfo & Pick<DeckCard, "printings"> & { oracle_id: string };
  /** Shown when more than one copy. */
  quantity?: number;
  mark?: CardMark;
  /** Commanders read as the head of the list. */
  bold?: boolean;
  proposedAdd?: boolean;
  proposedCut?: boolean;
  /** Drawn because it matches the active filter (nonmatches are not drawn). */
  filterMatch?: boolean;
  /** Purpose metadata, distinct from sourcing/status tags. */
  purpose?: string;
  selectable?: boolean;
  selected?: boolean;
  open?: boolean;
  touchSelecting?: boolean;
}

export const CardRow = memo(function CardRow({
  card, quantity = 1, mark, bold, proposedAdd, proposedCut = false, filterMatch, purpose,
  selectable = false, selected = false, open = false, touchSelecting = false,
}: CardRowProps) {
  const ui = useDeckUiActions();
  const price = card.printings ? copyPrices({ ...card, quantity }) : null;
  const hover = useCardHover();
  const inspect = useCardInspect();
  const change = proposedAdd ? "Proposed addition" : proposedCut ? "Proposed cut" : undefined;

  function onClick(e: MouseEvent) {
    // On touch, the details action starts selection. Then taps can add or
    // remove cards directly without reopening the sheet for each one.
    const touchSelection = touchSelecting && "pointerType" in e.nativeEvent && e.nativeEvent.pointerType === "touch";
    if (selectable && (touchSelection || e.ctrlKey || e.metaKey || e.shiftKey)) ui.toggleSelected(card.oracle_id);
    else ui.openCardPanel(open ? null : { oracleId: card.oracle_id, name: card.name });
  }

  // Enter on a focused row opens the card and goes no further.
  function onKeyDown(e: KeyboardEvent) {
    if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
    if (e.key === "?") { e.preventDefault(); e.stopPropagation(); inspect(card); }
    if (selectable && ((e.key === " " && e.shiftKey) || (e.key === "Enter" && (e.ctrlKey || e.metaKey || e.shiftKey)))) {
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) ui.toggleSelected(card.oracle_id);
      return;
    }
    if (e.key === "Enter") e.stopPropagation();
  }

  const cls = [
    styles.row,
    open && styles.open,
    bold && styles.bold,
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <button
      type="button"
      className={cls}
      data-oracle-id={proposedAdd ? undefined : card.oracle_id}
      data-filter-match={filterMatch || undefined}
      data-selected={selected || undefined}
      aria-current={open || undefined}
      aria-description={selected ? "Selected for bulk actions" : undefined}
      aria-keyshortcuts={selectable ? "Shift+Space" : undefined}
      onClick={onClick}
      onContextMenu={selectable ? (e) => {
        e.preventDefault();
        ui.toggleSelected(card.oracle_id);
      } : undefined}
      onKeyDown={onKeyDown}
      {...hover(card)}
    >
      <span className={styles.label}>
        <span className={styles.title}>
          <span className={styles.name}>{card.name}</span>
          {quantity > 1 && <span className={styles.quantity}>×{quantity}</span>}
          {card.printings && <PrintingMark picks={card.printings} />}
        </span>
        {purpose && <span className={styles.purpose}>{purpose}</span>}
      </span>
      {change && <span className={proposedAdd ? styles.add : styles.cut} title={change}>
        <span aria-hidden="true">{proposedAdd ? "+" : "−"}</span><span className="visually-hidden">{change}</span>
      </span>}
      {(!!mark?.memories || mark?.unplayable || mark?.illegal) && <span className={styles.marks}>
        {mark.illegal && <Mark kind="illegal" />}{mark.unplayable && <Mark kind="unplayable" />}{!!mark.memories && <Mark kind="memory" />}
      </span>}
      <span className={styles.cost} title="Inspect card (? on a focused row)" onClick={(e) => { e.stopPropagation(); inspect(card); }}>
        <ManaCost cost={card.mana_cost} />
      </span>
      <span className={styles.price}><Price currency={card.currency} title={card.printings ? "Chosen price for all copies" : undefined} cents={!price ? card.cents : price.unknown ? null : price.cents} column /></span>
    </button>
  );
});
