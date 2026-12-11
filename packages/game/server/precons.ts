import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import type { GameCards, PreconDeck, PreconSummary } from "../shared/contracts.ts";

interface Source { id: number; name: string; commanders: string[]; cards: { oracle_id: string; quantity: number; is_commander: boolean }[] }
let loaded: Map<number, { summary: PreconSummary; cards: GameCards }> | undefined;
/** Pool B (game-engine/rl/data/poolb-decks.json, from MTGJSON; NOTICE beside
 * it): the precons with one commander, which a bot can play. */
function load() {
  loaded ??= new Map((JSON.parse(readFileSync(new URL("../../game-engine/rl/data/poolb-decks.json", import.meta.url), "utf8")).decks as Source[])
    .filter(deck => deck.cards.filter(card => card.is_commander).length === 1)
    .map(deck => [deck.id, { summary: { id: deck.id, name: deck.name, commanders: deck.commanders },
      cards: deck.cards.map(card => ({ oracle_id: card.oracle_id, role: card.is_commander ? "commander" as const : "card" as const, quantity: card.quantity })) }]));
  return loaded;
}
export const precons = (): PreconSummary[] => [...load().values()].map(p => p.summary);
export function precon(id: number): PreconDeck | undefined {
  const found = load().get(id);
  return found && { precon: id, cards: found.cards, sha256: createHash("sha256").update(JSON.stringify(found.cards)).digest("hex") };
}
