import { inDeck } from "@mtg-ecosystem/deck-builder/formats";
import type { ComponentProps } from "react";
import { useIsPhone } from "../../../app/breakpoints.ts";
import { formatPrice } from "../../../domain/price.ts";
import { Button, Dialog } from "../../../ui/index.ts";
import { label, type PriceLink } from "./Choices.tsx";
import styles from "./Prices.module.css";

export default function Prices({ state, onClose }: ComponentProps<typeof PriceLink> & { onClose: () => void }) {
  const { cost, chosen } = state.computed;
  const phone = useIsPhone();
  if (!chosen) return null;
  const price = (n: number | null) => n == null ? "No price" : formatPrice(n,cost.currency);
  const summary = (name: string, cents: number, missing: number) => <div>
    {name}{missing > 0 && " subtotal"}<strong>{price(cents)}</strong>
    {chosen.copies - missing} of {chosen.copies} priced
  </div>;
  const diff = chosen.cents - cost.cents;
  const rows = state.cards.filter(c => inDeck(c) && c.printings);
  let defaults = cost.cents;
  return <Dialog title={<>Deck price · {state.deck.name}</>} width="lg" placement={phone ? "sheet" : "center"} onClose={onClose}
    footer={<><span className={styles.source}>{cost.store === "tcgplayer" ? "TCGplayer" : "Cardmarket"} through Scryfall · {cost.as_of?.slice(0,10)} · {cost.currency}</span><Button variant="primary" onClick={onClose}>Done</Button></>}>
    <div className={styles.totals}>{summary("Chosen printings", chosen.cents, chosen.unpriced)}{summary("Cheapest version",cost.cents,chosen.cheapest_unpriced)}</div>
    <p>{chosen.unpriced || chosen.cheapest_unpriced ? "Some copies have no quote. Subtotals include priced copies only." :
      `Your printings add ${price(diff)} across ${chosen.selected} chosen copies.`}</p>
    <table className={styles.table}>
      <thead><tr><th>Card</th><th>Printing</th><th>Chosen</th><th>Cheapest</th></tr></thead>
      <tbody>
        {rows.map(c => {
          const picks = c.printings!;
          const n = picks.reduce((sum,p) => sum + p.quantity,0);
          const sum = picks.reduce<number|null>((total,p) => total == null || p.cents == null ? null : total + p.cents*p.quantity,0);
          const low = c.cents == null ? null : c.cents*n;
          defaults -= low ?? 0;
          return <tr key={c.oracle_id}><td>{c.image_normal && <img src={c.image_normal} alt="" />}{n > 1 && `${n} × `}{c.name}
            <small>{picks.map(p => p.printing?.set_name ?? "No longer listed").join(", ")}</small></td>
            <td>{picks.map(p => <div key={p.id+p.finish}>{p.quantity > 1 && `${p.quantity} × `}{label(p)}{p.cents == null && " · No price"}</div>)}</td>
            <td>{price(sum)}</td><td>{price(low)}</td></tr>;
        })}
        {chosen.copies > chosen.selected && <tr><td colSpan={2}>{chosen.copies - chosen.selected} default copies</td><td>{price(defaults)}</td><td>{price(defaults)}</td></tr>}
      </tbody>
    </table>
    {state.cards.filter(c => inDeck(c) && c.cents == null).map(c => <p key={c.oracle_id}>{c.name} · No cheapest price</p>)}
  </Dialog>;
}
