import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import type { ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { GameCards, PreconDeck, PreconSummary } from "../shared/contracts.ts";

interface Source { id: number; name: string; commanders: string[]; cards: { oracle_id: string; quantity: number; is_commander: boolean }[] }
let loaded: Map<number, { summary: Pick<Source, "id" | "name" | "commanders">; cards: GameCards }> | undefined;
/** Pool B (game-engine/rl/data/poolb-decks.json, from MTGJSON; NOTICE beside
 * it): the precons with one or two commanders, which a bot can play. */
function load() {
  loaded ??= new Map((JSON.parse(readFileSync(new URL("../../game-engine/rl/data/poolb-decks.json", import.meta.url), "utf8")).decks as Source[])
    .filter(deck => [1, 2].includes(deck.cards.filter(card => card.is_commander).length))
    .map(deck => [deck.id, { summary: { id: deck.id, name: deck.name, commanders: deck.commanders },
      cards: deck.cards.map(card => ({ oracle_id: card.oracle_id, role: card.is_commander ? "commander" as const : "card" as const, quantity: card.quantity })) }]));
  return loaded;
}
export function precons(display: ApplicationPorts["commanderDisplay"], playable?: ReadonlySet<string>): PreconSummary[] {
  const decks = [...load().values()].map(({ summary, cards }) => ({
    summary, ids: cards.filter(card => card.role === "commander").map(card => card.oracle_id),
  }));
  const catalog = display(decks.flatMap(deck => deck.ids));
  return decks.map(({ summary, ids }) => {
    const commanders = ids.map(id => catalog.get(id));
    const colors = commanders.map(card => card?.colors).join("");
    return {
      ...summary,
      commanders_playable: playable ? ids.every(id => playable.has(id)) : null,
      color_identity: commanders.every(Boolean) ? [..."WUBRG"].filter(c => colors.includes(c)).join("") : null,
      commander_art: commanders.flatMap(card => card?.art ? [card.art] : []),
    };
  });
}
export function precon(id: number): PreconDeck | undefined {
  const found = load().get(id);
  return found && { precon: id, cards: found.cards, sha256: createHash("sha256").update(JSON.stringify(found.cards)).digest("hex") };
}
