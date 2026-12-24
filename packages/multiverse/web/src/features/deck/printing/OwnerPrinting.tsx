import { useState, Suspense } from "react";
import { api, type DeckCard } from "../../../api/client.ts";
import { Button, Loading } from "../../../ui/index.ts";
import { useDeck } from "../DeckStore.tsx";
import { Picker, PrintDetails } from "./Choices.tsx";
import printStyles from "./Choices.module.css";

export function OwnerPrinting({ card, editable }: { card: DeckCard; editable: boolean }) {
  const [open, setOpen] = useState(false);
  const { deckId, run } = useDeck();
  return <div className={printStyles.choices}>
    <PrintDetails card={card} />
    {editable && <Button size="sm" variant="ghost" onClick={() => setOpen(true)} aria-haspopup="dialog">
      {card.quantity > 1 ? "Assign printings" : card.printings ? "Change printing" : "Choose printing"}</Button>}
    {open && <Suspense fallback={<Loading />}><Picker oracleId={card.oracle_id} name={card.name}
      currency={card.currency} initial={card.printings} copies={card.quantity} cheapest={card.cents}
      onClose={() => setOpen(false)} save={async printings => !!await run(() => api.updateCard(deckId, card.oracle_id, { printings }))} /></Suspense>}
  </div>;
}
