// The formats, for the browser too: formats.json, the description the engine
// embeds, and what a deck must meet to be legal in one. Playable is another
// question, which the engine answers for each card. Ask a row for its values;
// never compare its id.
import ROWS from "../../game-engine/crates/contracts/formats.json" with { type: "json" };

/** A card's status in a format: https://scryfall.com/docs/api/cards#gameplay-fields */
export type Legality = "legal" | "not_legal" | "banned" | "restricted";
export interface Format {
  id: string;
  name: string;
  /** The format's key in Scryfall's `legalities`. */
  legality: string;
  deck: { min: number; max?: number };
  copies: number;
  sideboard: number;
  /** Absent: no command zone, colour identity or commander tax and damage. */
  commanders?: { max: number };
  life: number;
  players: { min: number; max: number };
  matches: number[];
}
/** In menu order. */
export const FORMATS: readonly Format[] = ROWS;
/** What a deck is unless someone says otherwise. */
export const DEFAULT_FORMAT = FORMATS[0]!;
export const FORMAT_IDS = FORMATS.map((format) => format.id);
export const findFormat = (id: unknown): Format | undefined => FORMATS.find((format) => format.id === id);
/** The row of an id the app stored. */
export function formatOf(id: string): Format {
  const format = findFormat(id);
  if (!format) throw new Error(`Unknown format ${id}`);
  return format;
}
/** In the deck itself: neither on the maybe list nor only in the sideboard. */
export const inDeck = (card: { maybe: number; quantity: number }): boolean => !card.maybe && card.quantity > 0;
/** In the format, if only as one copy. */
export const isLegal = (legality: Legality | null): boolean => legality === "legal" || legality === "restricted";
/** Whether a deck of `count` cards has a legal size. */
export const sizeFits = ({ deck }: Format, count: number): boolean => count >= deck.min && count <= (deck.max ?? Infinity);
/** Whether a deck may have this many commanders. */
export const commandersFit = ({ commanders }: Format, count: number): boolean => commanders ? count >= 1 && count <= commanders.max : count === 0;
export const playersFit = ({ players }: Format, count: number): boolean => count >= players.min && count <= players.max;
/** "100", or "60+" for a format without a maximum. */
export const sizeText = ({ deck }: Format): string => deck.min === deck.max ? String(deck.min) : `${deck.min}+`;
/** "59 of 60" for a deck too small or too large, else nothing. */
export function wrongSize(id: string, count: number): string | null {
  const format = formatOf(id), { min, max = min } = format.deck;
  return sizeFits(format, count) ? null : `${count} of ${count < min ? min : max}`;
}

/** SQL for a card's status in `format`; null until card data for it is loaded. */
export const legalitySql = (format: Format, column = "legalities"): string => `json_extract(${column}, '$.${format.legality}')`;
export const legalityIn = (format: Format, legalities: string): Legality | null => JSON.parse(legalities)[format.legality] ?? null;

/** The legalities of a token, or of a card the data no longer has. */
export const NEVER_LEGAL = JSON.stringify(Object.fromEntries(FORMATS.map(({ legality }) => [legality, "not_legal"])));

const WORD_NUMBERS: Record<string, number> = {
  one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7,
  eight: 8, nine: 9, ten: 10, eleven: 11, twelve: 12,
};
/** How many copies a card allows: a printed cap ("A deck can have up to seven
 * cards named..."), Infinity (basics, "A deck can have any number of cards
 * named..."), or else the format's number. Restricted beats a printed
 * exception (CR 113.6n). Only that sentence counts: "search your library for up
 * to three cards named Squadron Hawk" is an effect, not a deck-building rule. */
export function copyLimit(card: { type_line: string; oracle_text?: string }, format: Format, legality?: Legality | null): number {
  if (/\bBasic\b/.test(card.type_line)) return Infinity;
  if (legality === "restricted") return 1;
  const rule = (card.oracle_text ?? "").toLowerCase().match(/a deck can have (any number of|up to (\w+)) cards named/);
  if (!rule) return format.copies;
  return rule[2] ? WORD_NUMBERS[rule[2]] ?? format.copies : Infinity;
}

/** `quantity` counts both piles for a copy limit and for the banned list. */
export interface ProblemCard { oracle_id: string; name: string; quantity: number }
export type DeckProblem =
  | { code: "size"; count: number; min: number; max: number | null }
  | { code: "sideboard_size"; count: number; max: number }
  | { code: "commanders"; count: number; max: number }
  /** The format's card data has not been loaded, so nothing says what is legal. */
  | { code: "legality_unknown" }
  | { code: "color_identity"; color_identity: string } & ProblemCard
  | { code: "copies" | "restricted"; limit: number } & ProblemCard
  | { code: "banned" | "not_legal" } & ProblemCard;
export interface CheckedCard extends ProblemCard {
  /** Copies beside the deck; `quantity` is those in it. */
  side?: number;
  role: "card" | "commander" | "companion";
  type_line: string;
  oracle_text: string;
  color_identity: string;
  legality: Legality | null;
}

/** Why these cards, the maybe list left out, are not a legal deck of the format. */
export function deckProblems(format: Format, cards: readonly CheckedCard[]): DeckProblem[] {
  const problems: DeckProblem[] = [];
  const main = cards.filter((card) => card.role !== "companion");
  const count = main.reduce((n, card) => n + card.quantity, 0);
  if (!sizeFits(format, count)) problems.push({ code: "size", count, min: format.deck.min, max: format.deck.max ?? null });
  const beside = cards.reduce((n, card) => n + (card.side ?? 0), 0);
  if (beside > format.sideboard) problems.push({ code: "sideboard_size", count: beside, max: format.sideboard });
  const commanders = cards.filter((card) => card.role === "commander"), max = format.commanders?.max ?? 0;
  if (!commandersFit(format, commanders.length)) problems.push({ code: "commanders", count: commanders.length, max });
  if (cards.some((card) => card.legality === null)) problems.push({ code: "legality_unknown" });
  const identity = new Set(commanders.flatMap((card) => [...card.color_identity]));
  // Copies count by English name (CR 201.3b), over deck and sideboard together (CR 100.4a).
  const owned = (card: CheckedCard) => card.quantity + (card.side ?? 0);
  const copies = new Map<string, CheckedCard[]>();
  for (const card of main) copies.set(card.name, [...copies.get(card.name) ?? [], card]);
  for (const card of cards) {
    const { oracle_id, name, legality } = card, facts = { oracle_id, name, quantity: owned(card) };
    if (max && commanders.length && [...card.color_identity].some((color) => !identity.has(color)))
      problems.push({ code: "color_identity", ...facts, color_identity: card.color_identity });
    const same = copies.get(name);
    if (same?.[0] === card) {
      const quantity = same.reduce((n, other) => n + owned(other), 0), limit = copyLimit(card, format, legality);
      if (quantity > limit) problems.push({ code: legality === "restricted" ? "restricted" : "copies", ...facts, quantity, limit });
    }
    if (legality === "banned" || legality === "not_legal") problems.push({ code: legality, ...facts });
  }
  return problems;
}
