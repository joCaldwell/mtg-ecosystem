import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { commandersFit, DEFAULT_FORMAT, isLegal, sizeFits, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { ApplicationPorts, PublicDeck } from "@mtg-ecosystem/deck-builder/application";
import { commanderFacts } from "./game-view.ts";
import type { GameCards, PreconDeck, PreconPicture, PreconSummary } from "../shared/contracts.ts";

/** `cover` and `colors` are a deck's without commanders, which have their own. */
interface Source { id: number; name: string; cover?: string; colors?: string; commanders?: string[]; cards: { oracle_id: string; quantity: number; is_commander?: boolean }[] }
interface BotDeck extends Pick<Source, "id" | "name" | "cover" | "colors"> { commanders: string[]; ids: string[]; cards: GameCards }
let loaded: Map<number, BotDeck> | undefined;
const source = (path: string) => (JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8")) as { decks: Source[] }).decks;
/** Pool B (game-engine/rl/data/poolb-decks.json): the Commander precons, from
 * MTGJSON. data/bot-decks.json: decks without commanders, its ids from 10,000.
 * A NOTICE stands beside each. */
function load() {
  loaded ??= new Map([...source("../../game-engine/rl/data/poolb-decks.json"), ...source("../data/bot-decks.json")]
    .map(({ id, name, cover, colors, commanders = [], cards }) => [id, { id, name, cover, colors, commanders,
      ids: cards.filter(card => card.is_commander).map(card => card.oracle_id),
      cards: cards.map(card => ({ oracle_id: card.oracle_id, role: card.is_commander ? "commander" as const : "card" as const, quantity: card.quantity })) }]));
  return loaded;
}
const count = (cards: GameCards) => cards.reduce((n, card) => n + card.quantity, 0);
const shaped = (deck: BotDeck, format: Format) => commandersFit(format, deck.ids.length) && sizeFits(format, count(deck.cards));

/** The decks a bot can play in the format: every card legal there today. A
 * commander's deck was sold for its format, so only its commanders must be. */
export function precons(ports: ApplicationPorts, format: Format, playable?: ReadonlySet<string>): PreconSummary[] {
  const decks = [...load().values()].filter(deck => shaped(deck, format));
  const statuses = ports.legalities(format, [...new Set(decks.flatMap(deck => deck.cards.map(card => card.oracle_id)))]);
  const legal = (id: string, quantity = 1) => isLegal(statuses.get(id) ?? null) && (statuses.get(id) !== "restricted" || quantity === 1);
  const fits = decks.filter(({ ids, cards }) => ids.length ? ids.every(id => legal(id)) : cards.every(card => legal(card.oracle_id, card.quantity)));
  const catalog = ports.commanderDisplay(fits.flatMap(({ ids, cover }) => cover ? [cover] : ids));
  return fits.map(({ id, name, cover, colors, commanders, ids, cards }) => {
    const shown = (cover ? [cover] : ids).map(id => catalog.get(id));
    const identity = colors ?? (shown.every(Boolean) ? shown.map(card => card!.colors).join("") : null);
    return {
      id, name, commanders,
      commanders_playable: playable ? ids.every(id => playable.has(id)) : null,
      replacements: playable ? cards.reduce((total, { role, oracle_id, quantity }) =>
        total + (role === "card" && !(playable.has(oracle_id) && legal(oracle_id, quantity)) ? quantity : 0), 0) : null,
      color_identity: identity === null ? null : [..."WUBRG"].filter(c => identity.includes(c)).join(""),
      commander_art: shown.flatMap(card => card?.art ? [card.art] : []),
    };
  }).sort((a, b) => Number(b.commanders_playable) - Number(a.commanders_playable)
    || (a.replacements ?? 0) - (b.replacements ?? 0));
}
/** One bot deck, if it is built for `format`; the host checks its cards. */
export function precon(id: number, format?: Format): PreconDeck | undefined {
  const found = load().get(id);
  if (!found || format && !shaped(found, format)) return undefined;
  return { precon: id, name: found.name, cards: found.cards, sha256: createHash("sha256").update(JSON.stringify(found.cards)).digest("hex") };
}
/** The pictures of a precon's cards, for the browser of whoever plays it. Callers hold `sql`. */
export function preconPictures(ports: ApplicationPorts, id: number): PreconPicture[] {
  const cards = precon(id)?.cards ?? [], pictures = ports.cardPictures(cards.map(card => card.oracle_id));
  return cards.map(({ oracle_id, role, quantity }) => ({ role: role === "commander" ? role : "card", quantity, image_normal: pictures.get(oracle_id) ?? null }));
}
/** A precon with its whole list, as everyone in a lobby sees it. Callers hold `sql`. */
export function openPrecon(ports: ApplicationPorts, id: number): PublicDeck | undefined {
  const deck = precon(id, DEFAULT_FORMAT);
  if (!deck) return undefined;
  return { kind: "precon", precon: id, name: deck.name, ...commanderFacts(ports)(deck),
    cards: deck.cards.map(({ oracle_id, quantity, role }) => ({ name: ports.cardName(oracle_id) ?? oracle_id, quantity, role: role === "commander" ? "commander" : "card" })) };
}
