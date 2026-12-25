import { useState, Suspense } from "react";
import { api, type DeckCard } from "../../../api/client.ts";
import { Button, Loading } from "../../../ui/index.ts";
import { useDeck } from "../DeckStore.tsx";
import { besideDeck, CardPrintings, Picker } from "./Choices.tsx";
import printStyles from "./Choices.module.css";

export function OwnerPrinting({ card, editable }: { card: DeckCard; editable: boolean }) {
  return <div className={printStyles.choices}>
    <CardPrintings card={card} />
    {editable && <PrintingButtons key={card.oracle_id} card={card} />}
  </div>;
}

/** One button per pile the card has copies in. */
export function PrintingButtons({ card, disabled }: { card: DeckCard; disabled?: boolean }) {
  return <>
    {card.quantity > 0 && <PrintingButton card={card} disabled={disabled} />}
    {card.side > 0 && <PrintingButton card={besideDeck(card)} disabled={disabled} pile="side_printings" name={card.quantity > 0 ? "Sideboard printings" : undefined} />}
  </>;
}

function PrintingButton({ card, disabled, pile = "printings", name }: { card: DeckCard; disabled?: boolean; pile?: "printings" | "side_printings"; name?: string }) {
  const [open, setOpen] = useState(false);
  const { deckId, run } = useDeck();
  return <>
    <Button size="sm" disabled={disabled} onClick={() => setOpen(true)} aria-haspopup="dialog">
      {name ? name : card.quantity > 1 ? "Assign printings" : card.printings ? "Change printing" : "Choose printing"}</Button>
    {open && <Suspense fallback={<Loading />}><Picker oracleId={card.oracle_id} name={card.name}
      currency={card.currency} initial={card.printings} copies={card.quantity} cheapest={card.cents}
      onClose={() => setOpen(false)} save={async printings => !!await run(() => api.updateCard(deckId, card.oracle_id, { [pile]: printings }))} /></Suspense>}
  </>;
}
