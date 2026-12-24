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
