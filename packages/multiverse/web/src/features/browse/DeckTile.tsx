import type { ComponentProps } from "react";

import { request } from "../../api/transport.ts";
import type { Currency, PublicDeckQuery, PublicDeckTile } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { DeckCard, DeckGrid } from "../../mtg/index.ts";
import { Text } from "../../ui/index.ts";

export interface PublicDeckListing {
  decks: PublicDeckTile[]; total: number; currency: Currency; next_page: number | null;
  commander: { oracle_id: string; name: string } | null;
}
// GET /api/public/decks (§18.6). The query string is also Browse's own.
export function search(query: PublicDeckQuery) {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value == null) continue;
    for (const part of Array.isArray(value) ? value : [value]) params.append(key, String(part));
  }
  return params;
}
export const publicDecks = (q: PublicDeckQuery) => request<PublicDeckListing>("GET", `/api/public/decks?${search(q)}`);
// Budgets and tile prices are whole amounts in the viewer's currency.
export const amount = (cents: number, currency: Currency) => `${currency === "EUR" ? "€" : "$"}${Math.round(cents / 100).toLocaleString("en-US")}`;

/** Public deck tiles for Browse. */
export function DeckTiles({ decks, view }: { decks: readonly PublicDeckTile[]; view: ComponentProps<typeof DeckGrid>["view"] }) {
  return <DeckGrid view={view}>{decks.map(d => <DeckTile key={d.slug} deck={d} />)}</DeckGrid>;
}

function DeckTile({ deck }: { deck: PublicDeckTile }) {
  return <DeckCard name={deck.name} href={href({ page: "shared", slug: deck.slug })} art={deck.commander_art}
    identity={deck.color_identity} commanders={deck.commanders.join(" + ") || <Text tone="faint">No commander yet</Text>}>
    <a data-wide href={href({ page: "user", handle: deck.owner_handle })}>@{deck.owner_handle}</a>
    <span data-end title={`Every card at its cheapest printing${deck.price.unpriced ? `; ${deck.price.unpriced} unpriced` : ""}${deck.bracket ? `. Bracket ${deck.bracket.number}, ${deck.bracket.name}` : ""}`}>{amount(deck.price.cents, deck.price.currency as Currency)}</span>
  </DeckCard>;
}
