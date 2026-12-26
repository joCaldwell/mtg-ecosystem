import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { commandersFit, isLegal, sizeFits, type Format } from "@mtg-ecosystem/deck-builder/formats";
import type { ApplicationPorts } from "@mtg-ecosystem/deck-builder/application";
import type { GameCards, PreconDeck, PreconPicture, PreconSummary, Sideboard } from "../shared/contracts.ts";

/** `cover` and `colors` are a deck's without commanders, which have their own. */
interface Source { id: number; name: string; kind?: string; strong?: boolean; cover?: string; colors?: string; commanders?: string[]; cards: { oracle_id: string; quantity: number; is_commander?: boolean }[]; sideboard?: Sideboard }
interface BotDeck extends Pick<Source, "id" | "name" | "kind" | "strong" | "cover" | "colors" | "sideboard"> { commanders: string[]; ids: string[]; cards: GameCards }
let loaded: Map<number, BotDeck> | undefined;
const source = (path: string) => (JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8")) as { decks: Source[] }).decks;
/** Pool B (game-engine/rl/data/poolb-decks.json): the Commander precons, from
 * MTGJSON. data/bot-decks.json: decks without commanders, its ids from 10,000.
 * A NOTICE stands beside each. */
function load() {
  loaded ??= new Map([...source("../../game-engine/rl/data/poolb-decks.json"), ...source("../data/bot-decks.json")]
    .map(({ id, name, kind, strong, cover, colors, commanders = [], cards, sideboard }) => [id, { id, name, kind, strong, cover, colors, commanders, sideboard,
      ids: cards.filter(card => card.is_commander).map(card => card.oracle_id),
      cards: cards.map(card => ({ oracle_id: card.oracle_id, role: card.is_commander ? "commander" as const : "card" as const, quantity: card.quantity })) }]));
  return loaded;
}
const count = (cards: GameCards) => cards.reduce((n, card) => n + card.quantity, 0);
const shaped = (deck: BotDeck, format: Format) => commandersFit(format, deck.ids.length) && sizeFits(format, count(deck.cards));

/** Deck and sideboard, each card once with all its copies. */
function whole({ cards, sideboard = [] }: Pick<BotDeck, "cards" | "sideboard">) {
  const copies = new Map<string, number>();
  for (const { oracle_id, quantity } of [...cards, ...sideboard]) copies.set(oracle_id, (copies.get(oracle_id) ?? 0) + quantity);
  return Array.from(copies, ([oracle_id, quantity]) => ({ oracle_id, quantity }));
}

/** Main-deck copies that need basics, also used for the lobby's agreed substitutions. */
export function preconReplacements(cards: GameCards, rules: ReturnType<ApplicationPorts["cardRules"]>, playable: ReadonlySet<string>) {
  const remaining = new Map<string, number>();
  const ordered = [...cards].sort((a, b) => Number(b.role === "commander") - Number(a.role === "commander"));
  return ordered.flatMap(card => {
    const rule = rules.get(card.oracle_id), name = rule?.name ?? card.oracle_id;
    if (!rule || !isLegal(rule.legality) || !playable.has(card.oracle_id)) return [{ ...card, name }];
    const left = remaining.get(name) ?? rule.limit;
    remaining.set(name, Math.max(0, left - card.quantity));
    return card.quantity > left ? [{ ...card, name, quantity: card.quantity - left }] : [];
  });
}

/** The decks a bot can play in the format: every card legal there today. A
 * commander's deck was sold for its format, so only its commanders must be. */
export function precons(ports: ApplicationPorts, format: Format, playable?: ReadonlySet<string>): PreconSummary[] {
  const decks = [...load().values()].filter(deck => shaped(deck, format));
  const rules = ports.cardRules(format, [...new Set(decks.flatMap(deck => whole(deck).map(card => card.oracle_id)))]);
  const legal = (id: string, quantity = 1) => isLegal(rules.get(id)?.legality ?? null) && (rules.get(id)?.legality !== "restricted" || quantity === 1);
  const fits = decks.filter(({ ids, cards, sideboard }) => ids.length ? ids.every(id => legal(id)) : whole({ cards, sideboard }).every(card => legal(card.oracle_id, card.quantity)));
  const catalog = ports.commanderDisplay(fits.flatMap(({ ids, cover }) => cover ? [cover] : ids));
  return fits.map(({ id, name, kind, strong, cover, colors, commanders, ids, cards }) => {
    const shown = (cover ? [cover] : ids).map(id => catalog.get(id));
    const identity = colors ?? (shown.every(Boolean) ? shown.map(card => card!.colors).join("") : null);
    return {
      id, name, commanders, ...(kind && { kind }), ...(strong && { strong }),
      commanders_playable: playable ? ids.every(id => playable.has(id)) : null,
      replacements: playable ? preconReplacements(cards, rules, playable).reduce((total, card) =>
        total + (card.role === "card" ? card.quantity : 0), 0) : null,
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
  return { precon: id, name: found.name, cards: found.cards, ...(found.sideboard && { sideboard: found.sideboard }), sha256: createHash("sha256").update(JSON.stringify(found.cards)).digest("hex") };
}
/** The card that stands for a precon without commanders. */
export const preconCover = (id: number): string | undefined => load().get(id)?.cover;
/** The pictures of a precon's cards, for the browser of whoever plays it. Callers hold `sql`. */
export function preconPictures(ports: ApplicationPorts, id: number): PreconPicture[] {
  const cards = precon(id)?.cards ?? [], pictures = ports.cardPictures(cards.map(card => card.oracle_id));
  return cards.map(({ oracle_id, role, quantity }) => ({ role: role === "commander" ? role : "card", quantity, image_normal: pictures.get(oracle_id) ?? null }));
}
