import { lazy, Suspense, useState } from "react";
import type { Allocation, ChosenPrinting, DeckCard, DeckState } from "../../../api/client.ts";
import { formatPrice } from "../../../domain/price.ts";
import styles from "./Choices.module.css";

export const Picker = lazy(() => import("./Picker.tsx"));
const Prices = lazy(() => import("./Prices.tsx"));
export function label(p: Allocation) {
  return `${p.set} #${p.number}${p.finish === "nonfoil" ? "" : p.finish === "foil" ? " ✦ Foil" : " ✦ Etched"}`;
}

export function PrintDetails({ card }: { card: DeckCard }) {
  return <div className={styles.choices}>
    {card.printings?.map(p => <div key={p.id+p.finish}>
      <b>{card.quantity > 1 && `${p.quantity} × `}{label(p)}</b>
      <span>{p.printing ? [p.printing.set_name, p.printing.artist].filter(Boolean).join(" · ") : "No longer listed · default art"}</span>
      {p.cents == null ? "No price" : `${formatPrice(p.cents * p.quantity,card.currency)} chosen`}
    </div>)}
  </div>;
}

/** The card as its copies in the sideboard: their count and their printings. */
export const besideDeck = (card: DeckCard): DeckCard => ({ ...card, quantity: card.side, printings: card.side_printings });

/** The chosen printings of each pile, the sideboard's named when the deck has copies too. */
export function CardPrintings({ card }: { card: DeckCard }) {
  return <>
    {card.printings && <PrintDetails card={card} />}
    {card.side_printings && <>{card.quantity > 0 && <span>Sideboard</span>}<PrintDetails card={besideDeck(card)} /></>}
  </>;
}

export function PrintingMark({ picks }: { picks: ChosenPrinting[] }) {
  const p = picks[0];
  const title = picks.map(x => `${x.quantity} × ${label(x)}${x.printing ? "" : " (no longer listed)"}`).join(", ");
  return <span className={styles.mark} aria-label={title} title={title}>{picks.length > 1 ? `${picks.length} prints` :
    <>{p.set} #{p.number}{p.finish !== "nonfoil" && <span aria-hidden="true"> ✦</span>}</>}</span>;
}

export function PriceLink({ state }: { state: Pick<DeckState, "cards" | "computed"> & { deck: { name: string } } }) {
  const [open, setOpen] = useState(false);
  const { chosen, cost } = state.computed;
  if (!chosen) return null;
  return <>
    <button type="button" className={styles.link} aria-haspopup="dialog" onClick={() => setOpen(true)}>
      {formatPrice(chosen.cents,cost.currency)} chosen{chosen.unpriced ? " subtotal" : ""} · {formatPrice(cost.cents,cost.currency)} cheapest{cost.unpriced ? " subtotal" : ""} ▾
    </button>
    {open && <Suspense fallback={null}><Prices state={state} onClose={() => setOpen(false)} /></Suspense>}
  </>;
}
