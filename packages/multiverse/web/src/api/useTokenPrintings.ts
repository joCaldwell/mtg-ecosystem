import { useEffect, useState } from "react";
import type { TokenPrinting } from "./client.ts";
import { request } from "./transport.ts";

/** The deck-builder's per-read cap (`TOKEN_PRINTINGS_LIMIT`). */
const PER_READ = 100;
type Printings = ReadonlyMap<string, readonly TokenPrinting[]>;
const EMPTY: Printings = new Map();
// Read once per page load: a card's related tokens change only with a catalog refresh.
const known = new Map<string, readonly TokenPrinting[]>();
const reads = new Map<string, Promise<void>>();

/** The tokens each card makes (Scryfall's related cards, deck-builder
 * `tokenPrintings`), by creator oracle id, read once each as cards appear.
 * A failed read is asked again when the cards next change. */
export function useTokenPrintings(creators: readonly string[]): Printings {
  const [printings, setPrintings] = useState<Printings>(() => known.size ? new Map(known) : EMPTY);
  const key = [...new Set(creators)].sort().join(",");
  useEffect(() => {
    let current = true;
    const wanted = key ? key.split(",") : [];
    const missing = wanted.filter((id) => !reads.has(id));
    for (let at = 0; at < missing.length; at += PER_READ) {
      const ids = missing.slice(at, at + PER_READ);
      const read = request<{ creators: Record<string, TokenPrinting[]> }>("GET", `/api/token-printings?made_by=${ids.join(",")}`).then((body) => {
        for (const id of ids) known.set(id, body.creators[id] ?? []);
      }, () => { for (const id of ids) reads.delete(id); });
      for (const id of ids) reads.set(id, read);
    }
    // Reads another mount started count too.
    void Promise.all(wanted.map((id) => reads.get(id))).then(() => { if (current) setPrintings(new Map(known)); });
    return () => { current = false; };
  }, [key]);
  return printings;
}
