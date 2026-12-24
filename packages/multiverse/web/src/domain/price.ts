import type { Currency, Store } from "../api/client.ts";

// Prices arrive as whole cents (contract §4.4) so that totals are exact; this is
// the one place they become text.

export function formatPrice(cents: number, currency: Currency = "USD"): string {
  return `${currency === "EUR" ? "€" : "$"}${(cents / 100).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}

/** A deck's total to the whole unit, for a facts line ("about $161"). */
export function wholePrice(cents: number, currency: Currency = "USD"): string {
  return `${currency === "EUR" ? "€" : "$"}${Math.round(cents / 100).toLocaleString("en-US")}`;
}

/** The sentence that goes with a total, for a tooltip or a caption. */
export function costCaption(cost: { unpriced: number; as_of: string | null; store?: Store; currency?: Currency }): string {
  const parts = ["Every card at its cheapest printing"];
  if (cost.store) parts.push(`${cost.store === "tcgplayer" ? "TCGplayer" : "Cardmarket"} (${cost.currency})`);
  if (cost.as_of) parts.push(`Scryfall prices of ${cost.as_of.slice(0, 10)}`);
  if (cost.unpriced)
    parts.push(`${cost.unpriced} ${cost.unpriced === 1 ? "card has" : "cards have"} no price and ${cost.unpriced === 1 ? "is" : "are"} not counted`);
  return `${parts.join(". ")}.`;
}

export interface GroupCost {
  chosen?: boolean;
  currency?: Currency;
  cents: number;
  /** Cards (not copies) that have a price, and that do not. */
  priced: number;
  unpriced: number;
}

interface Priced {
  cents?: number | null;
  quantity: number;
  currency?: Currency;
  printings?: { quantity: number; cents: number | null }[];
}

/** Price every assigned copy and leave the rest at the cheapest price. */
export function copyPrices(card: Priced) {
  let cents = 0, unknown = 0, defaults = card.quantity;
  for (const p of card.printings ?? []) {
    defaults -= p.quantity;
    if (p.cents == null) unknown += p.quantity;
    else cents += p.cents * p.quantity;
  }
  if (card.cents == null) unknown += defaults;
  else cents += card.cents * defaults;
  return { cents, unknown };
}

export function costOf(cards: Priced[]): GroupCost {
  const cost: GroupCost = { currency: cards[0]?.currency, cents: 0, priced: 0, unpriced: 0 };
  for (const c of cards) {
    if (c.printings) cost.chosen = true;
    const { cents, unknown } = copyPrices(c);
    if (unknown) cost.unpriced++;
    if (unknown < c.quantity) cost.priced++;
    cost.cents += cents;
  }
  return cost;
}

/** The tooltip for a group's total. */
export function groupCostCaption(cost: GroupCost): string {
  const base = cost.chosen ? "This group with chosen printings" : "This group, every card at its cheapest printing";
  if (!cost.unpriced) return `${base}.`;
  return `${base}. ${cost.unpriced} ${cost.unpriced === 1 ? "card has" : "cards have"} no price and ${cost.unpriced === 1 ? "is" : "are"} not counted.`;
}
