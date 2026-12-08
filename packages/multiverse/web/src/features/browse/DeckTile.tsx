// One Public deck as Browse and Home show it, and the listing they read.

import { request } from "../../api/transport.ts";
import type { Currency, PublicDeckQuery, PublicDeckTile } from "../../api/client.ts";
import { href } from "../../app/routes.ts";
import { DeckCard } from "../../mtg/index.ts";
import { Text } from "../../ui/index.ts";
import styles from "./DeckTile.module.css";

export interface PublicDeckListing {
  decks: PublicDeckTile[]; total: number; currency: Currency; next_page: number | null;
  commander: { oracle_id: string; name: string } | null;
}
// GET /api/public/decks (§18.6). The query string is also Browse's own.
export const search = (q: PublicDeckQuery) => new URLSearchParams(Object.entries(q).filter(([, v]) => v != null).map(([k, v]) => [k, String(v)]));
export const publicDecks = (q: PublicDeckQuery) => request<PublicDeckListing>("GET", `/api/public/decks?${search(q)}`);
// Budgets and tile prices are whole amounts in the viewer's currency.
export const amount = (cents: number, currency: Currency) => `${currency === "EUR" ? "€" : "$"}${Math.round(cents / 100).toLocaleString("en-US")}`;

/** Tiles in Browse's grid. */
export function DeckTiles({ decks }: { decks: readonly PublicDeckTile[] }) {
  return <ul className={styles.roster}>{decks.map(d => <DeckTile key={d.slug} deck={d} />)}</ul>;
}

function DeckTile({ deck }: { deck: PublicDeckTile }) {
  return <DeckCard name={deck.name} href={href({ page: "shared", slug: deck.slug })} art={deck.commander_art}
    identity={deck.color_identity} category={deck.category} count={deck.card_count}
    commanders={deck.commanders.join(" + ") || <Text tone="faint">none yet</Text>}
    lineage={<a href={href({ page: "user", handle: deck.owner_handle })}>@{deck.owner_handle}</a>}>
    <span className={styles.figures}>
      <span title={`Every card at its cheapest printing${deck.price.unpriced ? `; ${deck.price.unpriced} unpriced` : ""}`}>{amount(deck.price.cents, deck.price.currency as Currency)}</span>
      {deck.bracket && <span title={deck.bracket.name}>B{deck.bracket.number}</span>}
      <span>{deck.views} view{deck.views === 1 ? "" : "s"}</span>
      {deck.copies > 0 && <span>{deck.copies} cop{deck.copies === 1 ? "y" : "ies"}</span>}
    </span>
  </DeckCard>;
}
