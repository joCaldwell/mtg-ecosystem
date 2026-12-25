import { nameIncludes } from "@mtg-ecosystem/deck-builder/card-names";
import type { NameSearch, PlayCard } from "@multiverse/game-ui";
import { api, type BoardRefusal } from "../../api/client.ts";

type Asks = Extract<BoardRefusal["code"], { remembers_choice: unknown }>["remembers_choice"]["asks"][number];
/** What a named card must be (CR 201.4a). */
export type NameFilter = Extract<Asks, { ask: "card_name" }>["filter"];

/** Names asked for at once, and shown at once. */
const FETCHED = 100, SHOWN = 60;

const typesOf = (typeLine: string) => typeLine.split(" — ")[0]!.toLowerCase().split(" ");
const kind = (type: string) => type === "kindred" ? "a kindred card" : `${/^[aei]/.test(type) ? "an" : "a"} ${type}`;
/** Why a card can't be named here, such as "is a land"; null when it can. */
function misfit(typeLine: string, { card_type, without = [], not_basic_land }: NameFilter): string | null {
  const types = typesOf(typeLine), barred = without.find((type) => types.includes(type));
  if (barred) return `is ${kind(barred)}`;
  if (not_basic_land && types.includes("basic") && types.includes("land")) return "is a basic land";
  return card_type && !types.includes(card_type) ? `isn’t ${kind(card_type)}` : null;
}

/** The names among these cards that fit, each once, under ids no table command takes for the cards. */
export function namedIn(cards: readonly PlayCard[], filter: NameFilter): PlayCard[] {
  const seen = new Set<string>();
  return cards.flatMap(({ id, face }) => {
    const line = face.typeLine ?? "";
    if (!line || seen.has(face.name) || typesOf(line).includes("token") || misfit(line, filter)) return [];
    seen.add(face.name);
    return [{ id: `name:${id}`, face }];
  });
}

/** Any card's name, from the site's own card search: a board that isn't a game yet has no seat to ask the game server from.
 * Each face is its own name (CR 201.4b). */
export const nameSearch = (filter: NameFilter): NameSearch => async (text, signal) => {
  const typed = text.replace(/"/g, " ").trim();
  if (!typed) return { total: 0, cards: [] };
  const find = async (query: string) => {
    const page = await api.search(query, { filterIdentity: false, limit: FETCHED }, signal);
    const faces = page.closest ? [] : page.cards.flatMap((card) => {
      const lines = card.type_line.split(" // ");
      return card.name.split(" // ").map((name, i) => ({ name, line: lines[i] ?? lines[0]!, image: i ? null : card.image_normal }));
    }).filter(({ name }) => nameIncludes(name, typed));
    return { faces, fit: faces.filter(({ line }) => !misfit(line, filter)), rest: page.closest ? 0 : page.total - page.cards.length };
  };
  const { fit, rest } = await find(`"${typed}"${filter.card_type ? ` t:${filter.card_type}` : ""}`);
  if (fit.length) return { total: fit.length + rest, cards: fit.slice(0, SHOWN).map(({ name, image }) => ({ id: `name:${name}`, face: { name, image } })) };
  const other = (await find(`"${typed}"`)).faces[0];
  return { total: 0, cards: [], misfit: other && `${other.name} ${misfit(other.line, filter) ?? ""}`.trim() };
};
