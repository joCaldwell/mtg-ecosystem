import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import type { ApplicationPorts, PublicDeck } from "@mtg-ecosystem/deck-builder/application";
import { commanderFacts } from "./game-view.ts";
import type { GameCards, PreconDeck, PreconPicture, PreconSummary } from "../shared/contracts.ts";

interface Source { id: number; name: string; commanders: string[]; cards: { oracle_id: string; quantity: number; is_commander: boolean }[] }
let loaded: Map<number, { summary: Pick<Source, "id" | "name" | "commanders">; cards: GameCards }> | undefined;
/** Pool B (game-engine/rl/data/poolb-decks.json, from MTGJSON; NOTICE beside
 * it): the precons with one or two commanders. */
function load() {
  loaded ??= new Map((JSON.parse(readFileSync(new URL("../../game-engine/rl/data/poolb-decks.json", import.meta.url), "utf8")).decks as Source[])
    .filter(deck => [1, 2].includes(deck.cards.filter(card => card.is_commander).length))
    .map(deck => [deck.id, { summary: { id: deck.id, name: deck.name, commanders: deck.commanders },
      cards: deck.cards.map(card => ({ oracle_id: card.oracle_id, role: card.is_commander ? "commander" as const : "card" as const, quantity: card.quantity })) }]));
  return loaded;
}
export function precons(display: ApplicationPorts["commanderDisplay"], playable?: ReadonlySet<string>): PreconSummary[] {
  const decks = [...load().values()].map(({ summary, cards }) => ({
    summary, cards, ids: cards.filter(card => card.role === "commander").map(card => card.oracle_id),
  }));
  const catalog = display(decks.flatMap(deck => deck.ids));
  return decks.map(({ summary, cards, ids }) => {
    const commanders = ids.map(id => catalog.get(id));
    const colors = commanders.map(card => card?.colors).join("");
    return {
      ...summary,
      commanders_playable: playable ? ids.every(id => playable.has(id)) : null,
      replacements: playable ? cards.reduce((total, card) =>
        total + (card.role === "card" && !playable.has(card.oracle_id) ? card.quantity : 0), 0) : null,
      color_identity: commanders.every(Boolean) ? [..."WUBRG"].filter(c => colors.includes(c)).join("") : null,
      commander_art: commanders.flatMap(card => card?.art ? [card.art] : []),
    };
  }).sort((a, b) => Number(b.commanders_playable) - Number(a.commanders_playable)
    || (a.replacements ?? 0) - (b.replacements ?? 0));
}
export function precon(id: number): PreconDeck | undefined {
  const found = load().get(id);
  return found && { precon: id, name: found.summary.name, cards: found.cards, sha256: createHash("sha256").update(JSON.stringify(found.cards)).digest("hex") };
}
/** The pictures of a precon's cards, for the browser of whoever plays it. Callers hold `sql`. */
export function preconPictures(ports: ApplicationPorts, id: number): PreconPicture[] {
  const cards = precon(id)?.cards ?? [], pictures = ports.cardPictures(cards.map(card => card.oracle_id));
  return cards.map(({ oracle_id, role, quantity }) => ({ role: role === "commander" ? role : "card", quantity, image_normal: pictures.get(oracle_id) ?? null }));
}
/** A precon with its whole list, as everyone in a lobby sees it. Callers hold `sql`. */
export function openPrecon(ports: ApplicationPorts, id: number): PublicDeck | undefined {
  const deck = precon(id);
  if (!deck) return undefined;
  return { kind: "precon", precon: id, name: deck.name, ...commanderFacts(ports)(deck),
    cards: deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role: role === "commander" ? "commander" : "card" })) };
}
